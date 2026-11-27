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

Le modèle de départ, `openweight-large`, est écrit en dur : Claude Code lit la
fenêtre de contexte au lancement et `/v1/models` ne désigne aucun modèle par
défaut. Le modèle se change ensuite avec `/model`, mais la fenêtre reste celle
d'`openweight-large`.

Configuration détaillée : [docs/clients/claude-code.md](../../docs/clients/claude-code.md).
