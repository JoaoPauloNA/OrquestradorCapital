use crate::panel_profile::{Apply, Profile};
use crate::{Context, IO_ERROR, ToolResult, state, validation};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use rustix::fs::{self, AtFlags, FileType, FlockOperation, Mode, OFlags};
use rustix::io::Errno;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::time::Duration;
use toml_edit::{DocumentMut, Item, Table, Value as TomlValue};

const DATABASE: &str = "painel.sqlite3";
const PROFILE_FILE: &str = "papeis.toml";
pub(crate) const DATABASE_ERROR: &str = "Não foi possível acessar o banco SQLite do painel.";
const INVALID_PROFILE: &str = "papeis.toml deve ser um arquivo regular de até 2 MB, sem links.";

pub(crate) fn random_id() -> Result<String, String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| IO_ERROR)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn regular(dir: &File, name: &str, flags: OFlags, mode: Mode) -> Result<Option<File>, String> {
    let descriptor = match fs::openat(
        dir,
        name,
        flags | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        mode,
    ) {
        Ok(descriptor) => descriptor,
        Err(Errno::NOENT) => return Ok(None),
        Err(_) => return Err(IO_ERROR.into()),
    };
    let file = File::from(descriptor);
    let metadata = file.metadata().map_err(|_| IO_ERROR)?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(IO_ERROR.into());
    }
    Ok(Some(file))
}

pub(crate) fn initialize(ctx: &Context) -> Result<Connection, String> {
    let directory = state::open_directory(&ctx.pasta)?;
    if matches!(
        fs::statat(&directory, DATABASE, AtFlags::SYMLINK_NOFOLLOW),
        Err(rustix::io::Errno::NOENT)
    ) {
        regular(
            &directory,
            DATABASE,
            OFlags::RDWR | OFlags::CREATE,
            Mode::RUSR | Mode::WUSR,
        )?
        .ok_or(DATABASE_ERROR)?;
    }
    let connection = store(ctx)?;
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS perfil (
                id INTEGER PRIMARY KEY CHECK(id=1),
                dados TEXT NOT NULL,
                atualizado_em TEXT NOT NULL
            );",
        )
        .map_err(|_| DATABASE_ERROR)?;
    Ok(connection)
}

pub(crate) fn store(ctx: &Context) -> Result<Connection, String> {
    let directory = state::open_directory(&ctx.pasta)?;
    // Closing an independent descriptor could release SQLite's POSIX file locks.
    let metadata =
        fs::statat(&directory, DATABASE, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| DATABASE_ERROR)?;
    if FileType::from_raw_mode(metadata.st_mode) != FileType::RegularFile || metadata.st_nlink != 1
    {
        return Err(DATABASE_ERROR.into());
    }
    let path = ctx.pasta.join(".orquestrador").join(DATABASE);
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NOFOLLOW
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| DATABASE_ERROR)?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(|_| DATABASE_ERROR)?;
    connection
        .execute_batch("PRAGMA trusted_schema=OFF;")
        .map_err(|_| DATABASE_ERROR)?;
    Ok(connection)
}

pub(crate) fn load(ctx: &Context) -> Result<Profile, String> {
    load_with_store(ctx, &store(ctx)?)
}

pub(crate) fn load_with_store(ctx: &Context, connection: &Connection) -> Result<Profile, String> {
    let existing: Option<String> = connection
        .query_row("SELECT dados FROM perfil WHERE id=1", [], |row| row.get(0))
        .optional()
        .map_err(|_| DATABASE_ERROR)?;
    match existing {
        Some(data) => {
            let profile: Profile = serde_json::from_str(&data).map_err(|_| DATABASE_ERROR)?;
            profile.validate()?;
            Ok(profile)
        }
        None => Profile::from_flow(ctx),
    }
}

pub(crate) fn save(ctx: &Context, profile: &Profile) -> Result<(), String> {
    profile.validate()?;
    let data = serde_json::to_string(profile).map_err(|_| DATABASE_ERROR)?;
    store(ctx)?
        .execute(
            "INSERT INTO perfil(id,dados,atualizado_em) VALUES (1, ?1, ?2)
         ON CONFLICT(id) DO UPDATE SET dados=excluded.dados, atualizado_em=excluded.atualizado_em",
            params![data, state::now()],
        )
        .map_err(|_| DATABASE_ERROR)?;
    Ok(())
}

fn read_profile(flow: &File) -> Result<Option<(String, Mode)>, String> {
    let file =
        regular(flow, PROFILE_FILE, OFlags::RDONLY, Mode::empty()).map_err(|_| INVALID_PROFILE)?;
    let Some(file) = file else { return Ok(None) };
    let mode = Mode::from_bits_truncate(
        (file.metadata().map_err(|_| INVALID_PROFILE)?.mode() & 0o777) as _,
    );
    let mut text = String::new();
    file.take(2_000_001)
        .read_to_string(&mut text)
        .map_err(|_| INVALID_PROFILE)?;
    if text.len() > 2_000_000 {
        return Err(INVALID_PROFILE.into());
    }
    Ok(Some((text, mode)))
}

fn table<'a>(document: &'a mut DocumentMut, section: &str) -> Result<&'a mut Table, String> {
    document
        .as_table_mut()
        .entry(section)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| "Seção existente de papeis.toml deve ser uma tabela.".into())
}

fn set(table: &mut Table, key: &str, value: impl Into<TomlValue>) {
    let mut value = value.into();
    if let Some(previous) = table.get(key).and_then(Item::as_value) {
        let decor = previous.decor().clone();
        *value.decor_mut() = decor;
    }
    table.insert(key, Item::Value(value));
}

fn valid_effective(profile: &Value) -> Result<(), String> {
    for role in ["LE", "QA1"]
        .into_iter()
        .chain((profile["QA2"]["ativo"] == true).then_some("QA2"))
    {
        let section = &profile[role];
        if !matches!(section["cli"].as_str(), Some("codex" | "claude" | "agy"))
            || section["modelo"]
                .as_str()
                .is_none_or(|model| model.trim().is_empty())
        {
            return Err(format!(
                "{role}: CLI e modelo devem estar definidos no perfil final."
            ));
        }
        if let Some(effort) = section.get("esforco")
            && effort
                .as_str()
                .is_none_or(|effort| effort.trim().is_empty())
        {
            return Err(format!(
                "{role}: esforço deve ser texto não vazio quando definido."
            ));
        }
    }
    for (role, flag) in [("LE", "subagentes"), ("QA2", "ativo")] {
        if profile[role]
            .get(flag)
            .is_some_and(|value| !value.is_boolean())
        {
            return Err(format!("{role}: {flag} deve ser booleano."));
        }
    }
    if profile["SA"]["modo"] == "subagente-do-LE" && profile["LE"]["subagentes"] != true {
        return Err("SA é subagente do LE, mas [LE] subagentes não é true.".into());
    }
    Ok(())
}

fn write_new(dir: &File, name: &str, mode: Mode, contents: &str) -> Result<(), String> {
    let mut file = regular(
        dir,
        name,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
        mode,
    )?
    .ok_or(IO_ERROR)?;
    let result = fs::fchmod(&file, mode)
        .map_err(std::io::Error::from)
        .and_then(|()| file.write_all(contents.as_bytes()))
        .and_then(|()| file.sync_all());
    if result.is_err() {
        let _ = fs::unlinkat(dir, name, AtFlags::empty());
    }
    result.map_err(|_| IO_ERROR.into())
}

fn publish_new(flow: &File, staging: &str) -> Result<(), String> {
    #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
    let moved = fs::renameat_with(
        flow,
        staging,
        flow,
        PROFILE_FILE,
        fs::RenameFlags::NOREPLACE,
    );
    #[cfg(not(any(target_vendor = "apple", target_os = "linux", target_os = "android")))]
    let moved = fs::linkat(flow, staging, flow, PROFILE_FILE, AtFlags::empty())
        .and_then(|()| fs::unlinkat(flow, staging, AtFlags::empty()));
    moved.map_err(|error| {
        if error == Errno::EXIST {
            "papeis.toml foi criado durante a operação. Reabra o painel antes de aplicar.".into()
        } else {
            IO_ERROR.into()
        }
    })
}

pub(crate) fn apply(ctx: &Context, input: &Apply, catalog: &Value) -> ToolResult {
    let (choices, mut warnings) = input.choices(catalog)?;
    let flow = fs::open(
        &ctx.pasta,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map(File::from)
    .map_err(|_| IO_ERROR)?;
    let internal = state::open_directory(&ctx.pasta)?;
    let lock = regular(
        &internal,
        "painel-aplicar.lock",
        OFlags::WRONLY | OFlags::CREATE,
        Mode::RUSR | Mode::WUSR,
    )?
    .ok_or(IO_ERROR)?;
    fs::flock(&lock, FlockOperation::LockExclusive).map_err(|_| IO_ERROR)?;

    let previous = read_profile(&flow)?;
    let original = previous.as_ref().map_or("", |(text, _)| text.as_str());
    let base = validation::profile_with_local(ctx, None)?;
    validation::profile_with_local(ctx, Some(original))?;
    let mut document = original
        .parse::<DocumentMut>()
        .map_err(|_| "papeis.toml inválido; o arquivo original foi preservado.")?;
    for (role, candidate) in choices {
        let config = table(&mut document, role)?;
        set(config, "cli", candidate.cli.clone());
        set(config, "modelo", candidate.modelo.clone());
        if candidate.esforco.is_empty() {
            config.remove("esforco");
            if base[role].get("esforco").is_some() {
                warnings.push(format!(
                    "{role}: o esforço continuará herdado do perfil base."
                ));
            }
        } else {
            set(config, "esforco", candidate.esforco.clone());
        }
    }
    if let Some(qa2) = input.perfil.papeis.get("QA2") {
        let base_active = base["QA2"]["ativo"] == true;
        if qa2.ativo || base_active || document.get("QA2").is_some() {
            set(table(&mut document, "QA2")?, "ativo", qa2.ativo);
        }
    }
    let limits = input.perfil.limites.as_object().unwrap();
    if !limits.is_empty() {
        let config = table(&mut document, "limites")?;
        for (key, value) in limits {
            set(config, key, value.as_i64().unwrap());
        }
    }
    let rendered = document.to_string();
    let effective = validation::profile_with_local(ctx, Some(&rendered))?;
    valid_effective(&effective)?;
    let path = ctx.pasta.join(PROFILE_FILE);
    if previous.is_some() && rendered == original {
        return Ok(json!({"arquivo": path, "backup": null, "avisos": warnings, "alterado": false}));
    }
    let nonce = random_id()?;
    let staging = format!(".papeis.{nonce}.tmp");
    let backup = format!("papeis.backup.{nonce}.toml");
    let mode = previous
        .as_ref()
        .map_or(Mode::RUSR | Mode::WUSR, |(_, mode)| *mode);
    write_new(&flow, &staging, mode, &rendered)?;
    let published = (|| -> Result<Value, String> {
        let current = read_profile(&flow)?;
        if current != previous {
            return Err(
                "papeis.toml mudou durante a operação. Reabra o painel antes de aplicar.".into(),
            );
        }
        let backup = if let Some((original, _)) = previous {
            write_new(&internal, &backup, Mode::RUSR | Mode::WUSR, &original)?;
            internal.sync_all().map_err(|_| IO_ERROR)?;
            fs::renameat(&flow, &staging, &flow, PROFILE_FILE).map_err(|_| IO_ERROR)?;
            Some(ctx.pasta.join(".orquestrador").join(backup))
        } else {
            publish_new(&flow, &staging)?;
            None
        };
        flow.sync_all().map_err(|_| IO_ERROR)?;
        Ok(json!({"arquivo": path, "backup": backup, "avisos": warnings, "alterado": true}))
    })();
    let _ = fs::unlinkat(&flow, &staging, AtFlags::empty());
    published
}
