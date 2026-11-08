# Greffon OpenCode

`albert-modeles.js` interroge `GET /v1/models` du proxy au démarrage et ajoute
les modèles Albert à la liste d'OpenCode, fenêtre de contexte comprise. Sans
lui, seuls les modèles écrits à la main dans `opencode.json` apparaissent dans
`/model`.

```bash
mkdir -p ~/.config/opencode/plugin
cp albert-modeles.js ~/.config/opencode/plugin/
opencode reload
```

Le greffon interroge `http://127.0.0.1:8080/v1` dès son chargement, avant
qu'OpenCode ait lu sa configuration. Sur une autre adresse, il découvre les
modèles un passage plus tard : le premier `opencode models` d'une instance
neuve ne montre alors que ceux écrits dans `opencode.json`.

Le fichier est écrit pour OpenCode 2. Pour OpenCode 1, prendre
[celui de la version 0.24.0](https://codeberg.org/jbousquie/llm-proxy/src/tag/v0.24.0/clients/opencode/albert-modeles.js),
puis relancer OpenCode : `opencode reload` n'existe pas en version 1.

Configuration détaillée : [docs/clients/opencode.md](../../docs/clients/opencode.md).
