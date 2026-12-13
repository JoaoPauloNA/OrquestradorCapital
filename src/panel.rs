use crate::executions::{self, Executions};
use crate::panel_profile::{Apply, Preview, Profile, ROLES};
use crate::{Context, IO_ERROR, ToolResult, catalog, context, metrics, panel_files};
use axum::extract::{
    DefaultBodyLimit, Path, Query, Request, State,
    rejection::{JsonRejection, QueryRejection},
};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use tokio::signal::unix::{SignalKind, signal};

const INDEX: &str = include_str!("../web/index.html");
const CSS: &str = include_str!("../web/app.css");
const JAVASCRIPT: &str = include_str!("../web/app.js");

const CSP: &str = "default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";

struct Panel {
    context: Arc<Context>,
    executions: Arc<Executions>,
    refreshing: AtomicBool,
    host: String,
    origin: String,
    csrf: String,
    catalog: RwLock<Value>,
}

impl Panel {
    fn catalog(&self) -> Result<Value, String> {
        self.catalog
            .read()
            .map(|catalog| catalog.clone())
            .map_err(|_| IO_ERROR.into())
    }
}

type Shared = Arc<Panel>;
type ApiResult<T = Value> = Result<Json<T>, ApiError>;

struct ApiError(StatusCode, String);

impl ApiError {
    fn invalid(error: String) -> Self {
        Self(StatusCode::UNPROCESSABLE_ENTITY, error)
    }

    fn internal() -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, IO_ERROR.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"erro": self.1}))).into_response()
    }
}

pub(crate) fn run(args: &[OsString]) -> Result<(), String> {
    if matches!(args, [arg] if arg == "--ajuda" || arg == "--help" || arg == "-h") {
        println!(
            "Uso: orquestrador painel --pasta /fluxo [--perfil-padrao /papeis.toml] [--porta 0]"
        );
        return Ok(());
    }
    let mut port = None;
    let mut common = Vec::new();
    for pair in args.chunks(2) {
        if pair[0] == "--porta" {
            if port.is_some() {
                return Err("Informe --porta uma única vez.".into());
            }
            port = Some(
                pair.get(1)
                    .and_then(|value| value.to_str())
                    .and_then(|value| value.parse::<u16>().ok())
                    .ok_or("Informe porta entre 0 e 65535.")?,
            );
        } else {
            common.extend_from_slice(pair);
        }
    }
    let context = context(&common)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Falha ao iniciar runtime HTTP: {error}"))?;
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port.unwrap_or(0)))
            .await
            .map_err(|error| format!("Falha ao abrir painel local: {error}"))?;
        let host = listener.local_addr().map_err(|_| IO_ERROR)?.to_string();
        let origin = format!("http://{host}");
        let context = Arc::new(context);
        let executions = {
            let context = context.clone();
            tokio::task::spawn_blocking(move || -> Result<_, String> {
                let executions = Executions::open(context.clone())?;
                metrics::initialize(&context)?;
                Ok(executions)
            })
            .await
            .map_err(|_| IO_ERROR)??
        };
        let mut interrupt = signal(SignalKind::interrupt()).map_err(|_| IO_ERROR)?;
        let mut terminate = signal(SignalKind::terminate()).map_err(|_| IO_ERROR)?;
        let catalog = tokio::task::spawn_blocking(catalog::discover)
            .await
            .map_err(|_| IO_ERROR)?;
        let shared = Arc::new(Panel {
            context,
            executions: executions.clone(),
            refreshing: AtomicBool::new(false),
            host,
            origin,
            csrf: panel_files::random_id()?,
            catalog: RwLock::new(catalog),
        });
        let app = Router::new()
            .route(
                "/",
                get(|| async { asset("text/html; charset=utf-8", INDEX) }),
            )
            .route(
                "/app.css",
                get(|| async { asset("text/css; charset=utf-8", CSS) }),
            )
            .route(
                "/app.js",
                get(|| async { asset("text/javascript; charset=utf-8", JAVASCRIPT) }),
            )
            .route("/api/painel", get(bootstrap))
            .route("/api/perfil", put(save_profile))
            .route("/api/previa", post(preview))
            .route("/api/aplicar", post(apply))
            .route("/api/catalogo/atualizar", post(refresh))
            .route("/api/execucoes/previa", post(execution_preview))
            .route("/api/execucoes", get(execution_list).post(execution_submit))
            .route("/api/execucoes/{id}", get(execution_get))
            .route("/api/execucoes/{id}/cancelar", post(execution_cancel))
            .route("/api/execucoes/{id}/avaliar", post(execution_evaluate))
            .route("/api/metricas", get(metrics_report))
            .route("/api/qualidade", get(quality_list).post(quality_save))
            .fallback(|| async { ApiError(StatusCode::NOT_FOUND, "Rota inexistente.".into()) })
            .layer(DefaultBodyLimit::max(256 * 1024))
            .layer(middleware::from_fn_with_state(shared.clone(), secure))
            .with_state(shared.clone());
        println!("{}", shared.origin);
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                tokio::select! {
                    _ = interrupt.recv() => {},
                    _ = terminate.recv() => {},
                }
                let _ = tokio::task::spawn_blocking(move || executions.shutdown()).await;
            })
            .await
            .map_err(|error| format!("Falha no painel local: {error}"))
    })
}

fn asset(content_type: &'static str, contents: &'static str) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, content_type)], contents)
}

async fn secure(State(panel): State<Shared>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    let mutation = !matches!(*request.method(), Method::GET | Method::HEAD);
    let valid_origin = origin == Some(panel.origin.as_str());
    let response = if host != Some(panel.host.as_str())
        || headers.get_all(header::HOST).iter().count() != 1
        || (headers.contains_key(header::ORIGIN) && !valid_origin)
        || headers.get_all(header::ORIGIN).iter().count() > 1
    {
        ApiError(
            StatusCode::FORBIDDEN,
            "Origem ou Host fora do painel local.".into(),
        )
        .into_response()
    } else if mutation
        && (!valid_origin
            || headers.get_all("x-csrf-token").iter().count() != 1
            || headers
                .get("x-csrf-token")
                .and_then(|value| value.to_str().ok())
                != Some(panel.csrf.as_str()))
    {
        ApiError(
            StatusCode::FORBIDDEN,
            "Origem ou token de segurança inválido.".into(),
        )
        .into_response()
    } else {
        next.run(request).await
    };
    let mut response = response;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn body<T>(result: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    result.map(|Json(value)| value).map_err(|error| {
        ApiError(
            error.status(),
            "Envie um corpo JSON válido de acordo com a rota.".into(),
        )
    })
}

async fn blocking(work: impl FnOnce() -> ToolResult + Send + 'static) -> ApiResult {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| ApiError::internal())?
        .map(Json)
        .map_err(ApiError::invalid)
}

async fn bootstrap(State(panel): State<Shared>) -> ApiResult {
    blocking(move || {
        let profile = panel_files::load(&panel.context)?;
        Ok(json!({
            "projeto": panel.context.pasta, "papeis": ROLES, "perfil": profile,
            "catalogo": panel.catalog()?, "csrf": panel.csrf
        }))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    perfil: Profile,
}

async fn save_profile(
    State(panel): State<Shared>,
    payload: Result<Json<Save>, JsonRejection>,
) -> ApiResult {
    let Save { perfil } = body(payload)?;
    blocking(move || {
        panel_files::save(&panel.context, &perfil)?;
        Ok(json!({"perfil": perfil}))
    })
    .await
}

async fn preview(
    State(panel): State<Shared>,
    payload: Result<Json<Preview>, JsonRejection>,
) -> ApiResult {
    let input = body(payload)?;
    blocking(move || input.run(&panel.catalog()?)).await
}

async fn apply(
    State(panel): State<Shared>,
    payload: Result<Json<Apply>, JsonRejection>,
) -> ApiResult {
    let input = body(payload)?;
    blocking(move || panel_files::apply(&panel.context, &input, &panel.catalog()?)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Refresh {}

async fn refresh(
    State(panel): State<Shared>,
    payload: Result<Json<Refresh>, JsonRejection>,
) -> ApiResult {
    body(payload)?;
    if panel.refreshing.swap(true, Ordering::AcqRel) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "O catálogo já está sendo atualizado.".into(),
        ));
    }
    blocking(move || {
        struct RefreshGuard<'a>(&'a AtomicBool);
        impl Drop for RefreshGuard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _guard = RefreshGuard(&panel.refreshing);
        let catalog = catalog::discover();
        *panel.catalog.write().map_err(|_| IO_ERROR)? = catalog.clone();
        Ok(json!({"catalogo": catalog}))
    })
    .await
}

impl From<executions::Error> for ApiError {
    fn from(error: executions::Error) -> Self {
        match error {
            executions::Error::Invalid(message) => Self::invalid(message),
            executions::Error::Internal => Self::internal(),
            executions::Error::Conflict(message) => Self(StatusCode::CONFLICT, message.into()),
            executions::Error::NotFound => {
                Self(StatusCode::NOT_FOUND, "Execução não encontrada.".into())
            }
        }
    }
}

async fn execution_blocking<T: Serialize + Send + 'static>(
    work: impl FnOnce() -> Result<T, executions::Error> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| ApiError::internal())?
        .map(Json)
        .map_err(ApiError::from)
}

async fn execution_preview(
    State(panel): State<Shared>,
    payload: Result<Json<executions::Preview>, JsonRejection>,
) -> ApiResult {
    let input = body(payload)?;
    execution_blocking(move || {
        let catalog = panel.catalog().map_err(|_| executions::Error::Internal)?;
        panel.executions.preview(input, &catalog)
    })
    .await
}

async fn execution_submit(
    State(panel): State<Shared>,
    payload: Result<Json<executions::Submit>, JsonRejection>,
) -> ApiResult {
    let input = body(payload)?;
    execution_blocking(move || {
        let catalog = panel.catalog().map_err(|_| executions::Error::Internal)?;
        panel.executions.submit(input, &catalog)
    })
    .await
}

async fn execution_list(
    State(panel): State<Shared>,
    query: Result<Query<executions::Page>, QueryRejection>,
) -> ApiResult {
    let Query(page) =
        query.map_err(|_| ApiError::invalid("Página de histórico inválida.".into()))?;
    execution_blocking(move || panel.executions.list(page)).await
}

async fn execution_get(State(panel): State<Shared>, Path(id): Path<String>) -> ApiResult {
    execution_blocking(move || {
        let mut result = panel.executions.get(&id)?;
        if result["execucao"]["estado"] == "concluida" {
            result["avaliacao"] = json!(metrics::evaluation(&panel.context, &id)?);
        }
        Ok(result)
    })
    .await
}

async fn execution_cancel(
    State(panel): State<Shared>,
    Path(id): Path<String>,
    payload: Result<Json<Refresh>, JsonRejection>,
) -> ApiResult {
    body(payload)?;
    execution_blocking(move || panel.executions.cancel(&id)).await
}

async fn metrics_report(State(panel): State<Shared>) -> ApiResult<metrics::Report> {
    execution_blocking(move || metrics::report(&panel.context)).await
}

async fn execution_evaluate(
    State(panel): State<Shared>,
    Path(id): Path<String>,
    payload: Result<Json<metrics::EvaluationInput>, JsonRejection>,
) -> ApiResult<metrics::Evaluation> {
    let input = body(payload)?;
    execution_blocking(move || metrics::evaluate(&panel.context, id, input.aprovada)).await
}

async fn quality_list(State(panel): State<Shared>) -> ApiResult {
    execution_blocking(move || {
        crate::quality::list(&panel.context).map_err(executions::Error::Invalid)
    })
    .await
}
async fn quality_save(
    State(panel): State<Shared>,
    payload: Result<Json<Value>, JsonRejection>,
) -> ApiResult {
    let input = body(payload)?;
    execution_blocking(move || {
        crate::quality::save(&panel.context, input).map_err(executions::Error::Invalid)
    })
    .await
}
