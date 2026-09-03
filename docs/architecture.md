# Architecture

Le trajet d'une requête, de son entrée dans le proxy à sa sortie, en deux
schémas : l'aller puis le retour. La carte des modules et le pipeline
d'intercepteurs sont dans `documentation.pdf`, section "Architecture".

## L'aller

Chaque protocole est traduit vers OpenAI à l'entrée. L'audio ne l'est pas : son
multipart part chez Albert tel quel.

```mermaid
flowchart LR
    cli["<strong>Client OpenAI, Client Web</strong><br/>POST /v1/chat/completions"]
    dbeaver["<strong>Client API Responses</strong><br/>DBeaver<br/>POST /v1/responses"]
    claude["<strong>Client Anthropic</strong><br/>Claude Code<br/>POST /v1/messages"]
    audio["<strong>Client de transcription</strong><br/>POST /v1/audio/transcriptions"]

    trad_resp["translate/responses/<br/>Responses vers OpenAI"]
    trad_anth["translate/<br/>Anthropic vers OpenAI"]

    http["Cœur commun<br/>http + endpoints + routeur"]
    backend["<strong>Client Albert API Backend</strong><br/>client reqwest, authentification Bearer<br/>sanitize_message -> identifiants raccourcis<br/>bridge_tool_to_user -> ordre des rôles"]
    retry["retry::execute_with_retry<br/>classify : RPM / RPD / TPD<br/>throttle : cooldown par modèle<br/>backoff<br/>pannes 502 / 503 : reprise sans plafond"]
    albert(["Albert API"])

    cli --> http
    dbeaver --> trad_resp --> http
    claude --> trad_anth --> http
    http -->|ChatCompletionRequest| backend
    audio -->|multipart relayé tel quel| backend
    backend -->|sauf RETRY_ENABLED=false| retry --> albert

style dbeaver fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style claude fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style cli fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style audio fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style backend fill:#fcbcbc,stroke:#dc2626,stroke-width:2px,color:#7f1d1d
```

## Le retour

Deux trajets, selon qu'Albert répond en flux ou d'un bloc.

En flux, `flux/` formate lui-même les octets avec l'émetteur du protocole
demandé. Le texte part aussitôt, les appels d'outils sont retenus : le pipeline
travaille sur une réponse entière, il ne voit donc la fin qu'à la clôture et la
rend par ce même émetteur.

D'un bloc, quand le client demande `stream=false` ou que `STREAM_ENABLED=false`,
la réponse passe d'abord par le pipeline. Elle repart en JSON, ou par le
convertisseur SSE de son protocole si un flux a été demandé.

```mermaid
flowchart LR
    flux_src(["Albert : flux SSE"])
    flux["flux/<br/>accumule et retient<br/>les appels d'outils"]
    pipe_f["InterceptorPipeline<br/>sur la fin de la réponse"]
    emetteur["flux/openai/, flux/anthropic/,<br/>flux/responses/<br/>un émetteur par protocole"]
    client_f(["Client<br/>SSE au fil de l'eau"])

    flux_src --> flux
    flux -->|le texte, aussitôt| emetteur
    flux -->|la fin, à la clôture| pipe_f -->|fin corrigée| emetteur
    emetteur --> client_f

    entiere_src(["Albert : réponse entière"])
    pipe_e["InterceptorPipeline (traits.rs)<br/>tool_call_fixer : le XML devient du JSON<br/>tool_call_sanitizer, tool_call_args_repair"]
    trad_anth_s["translate/<br/>OpenAI vers Anthropic"]
    trad_resp_s["translate/responses/<br/>OpenAI vers Responses"]
    sse_oai["streaming/openai/"]
    sse_anth["streaming/anthropic/"]
    sse_resp["flux/responses/"]
    json_oai(["Client OpenAI<br/>JSON"])
    flux_oai(["Client OpenAI<br/>SSE"])
    json_anth(["Client Anthropic<br/>JSON"])
    flux_anth(["Client Anthropic<br/>SSE"])
    json_resp(["Client Responses<br/>JSON"])
    flux_resp(["Client Responses<br/>SSE"])

    entiere_src --> pipe_e
    pipe_e --> json_oai
    pipe_e -->|stream=true| sse_oai --> flux_oai
    pipe_e --> trad_anth_s --> json_anth
    trad_anth_s -->|stream=true| sse_anth --> flux_anth
    pipe_e --> trad_resp_s --> json_resp
    pipe_e -->|stream=true| sse_resp --> flux_resp

style client_f fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style json_oai fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style flux_oai fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style json_anth fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style flux_anth fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style json_resp fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style flux_resp fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
```
