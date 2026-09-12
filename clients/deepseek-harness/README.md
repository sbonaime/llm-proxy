# Lanceur DeepSeek Harness

`dsh-albert.mjs` lit `GET /v1/models` sur le proxy, écrit
`~/.dsh/llm-proxy.patch.json` avec les modèles de conversation et leur fenêtre
de contexte, puis lance `dsh` avec ce patch. Ils apparaissent dans `/model` sous
la route `Albert (llm-proxy)`, à côté des modèles DeepSeek.

```bash
node dsh-albert.mjs                                  # interface web
node dsh-albert.mjs --profile headless "tâche"       # une tâche, sans interface
```

Demande Node 24.2 ou plus. `LLM_PROXY_URL` change l'adresse du proxy
(`http://127.0.0.1:8080` par défaut), `PROXY_API_KEY` porte son jeton.

Configuration détaillée : [docs/clients/deepseek-harness.md](../../docs/clients/deepseek-harness.md).
