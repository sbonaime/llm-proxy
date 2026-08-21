# Greffon OpenCode

`albert-modeles.js` interroge `GET /v1/models` du proxy au démarrage et ajoute
les modèles Albert à la liste d'OpenCode, fenêtre de contexte comprise. Sans
lui, seuls les modèles écrits à la main dans `opencode.json` apparaissent dans
`/model`.

```bash
mkdir -p ~/.config/opencode/plugin
cp albert-modeles.js ~/.config/opencode/plugin/
```

Relancer OpenCode après la copie.

Configuration détaillée : [docs/clients/opencode.md](../../docs/clients/opencode.md).
