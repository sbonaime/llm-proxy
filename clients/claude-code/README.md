# Lanceurs de Claude Code

Trois scripts équivalents, un par système. Ils posent les variables
`ANTHROPIC_*` vers le proxy et la fenêtre de contexte du modèle de départ,
réduisent le trafic vers Anthropic, puis ouvrent Claude Code en mode `manual`
(il demande avant chaque action). Rien n'est écrit dans la configuration
globale du client.

- `claude-albert.sh` : Linux et macOS.
- `claude-albert.ps1` : Windows, PowerShell.
- `claude-albert.cmd` : Windows, double-clic, appelle le `.ps1`.

Le proxy doit déjà tourner sur `127.0.0.1:8080`. `LLM_PROXY_URL` change
cette adresse.

```bash
./claude-albert.sh
LLM_PROXY_URL=http://127.0.0.1:8082 ./claude-albert.sh
```

Le modèle se change ensuite avec `/model` dans Claude Code. La fenêtre de
contexte, elle, reste celle du modèle de départ : relancer le script après un
changement.

Configuration détaillée : [docs/clients/claude-code.md](../../docs/clients/claude-code.md).
