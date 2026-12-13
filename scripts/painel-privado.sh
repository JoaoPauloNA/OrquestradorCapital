#!/bin/sh
# Run on the computer where the browser will be opened.
set -eu
if [ "$#" -lt 1 ] || [ "$#" -gt 2 ]; then
    echo "Uso: $0 alias-ssh-do-mac [alias-ssh-do-lxc]" >&2
    exit 2
fi
for host in "$@"; do
    case "$host" in ''|-*|*[!a-zA-Z0-9_.-]*) echo "Use um alias SSH sem opções." >&2; exit 2;; esac
done
port=${ORQUESTRADOR_PORTA:-8765}
case "$port" in ''|0*|*[!0-9]*|??????*) echo "Porta inválida." >&2; exit 2;; esac
[ "$port" -le 65535 ] || exit 2
dest=$1
if [ "$#" = 2 ]; then set -- -J "$2"; else set --; fi
echo "Após conectar, abra http://127.0.0.1:$port no computador deste navegador."
exec ssh -N -T -a -x -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 \
    -o ServerAliveCountMax=3 -o StrictHostKeyChecking=yes "$@" \
    -L "127.0.0.1:$port:127.0.0.1:$port" "$dest"
