# Architecture

Le trajet d'une requête, de son entrée dans le proxy à sa sortie. La carte des
modules et le pipeline d'intercepteurs sont dans `documentation.pdf`, section
"Architecture".

Deux trajets de sortie, selon que la réponse d'Albert arrive en flux ou d'un
bloc. En flux, `flux/` formate lui-même les octets avec l'émetteur du protocole
demandé et le pipeline ne corrige que la fin de la réponse, rendue par ce même
émetteur. D'un bloc, la réponse entière passe par le pipeline, puis repart en
JSON ou, si le client a demandé un flux, par le convertisseur SSE de son
protocole.

```mermaid
flowchart TD
    cli["<strong>Client OpenAI, Client Web</strong><br/>POST /v1/chat/completions"]
    dbeaver["<strong>Client API Responses</strong><br/>DBeaver<br/>POST /v1/responses"]
    claude["<strong>Client Anthropic</strong><br/>Claude Code<br/>POST /v1/messages"]
    audio["<strong>Client de transcription</strong><br/>albert-atelier<br/>POST /v1/audio/transcriptions"]

    trad_resp["translate/responses/<br/>Responses vers OpenAI"]
    trad_anth["translate/<br/>Anthropic vers OpenAI"]

    http["Cœur commun<br/>http + endpoints + routeur"]
    backend["<strong>Client Albert API Backend</strong><br/>client reqwest, authentification Bearer<br/>sanitize_message -> identifiants raccourcis<br/>bridge_tool_to_user -> ordre des rôles"]
    retry["retry::execute_with_retry<br/>classify : RPM / RPD / TPD<br/>throttle : cooldown par modèle<br/>backoff<br/>pannes 502 / 503 : reprise sans plafond"]
    pipeline["InterceptorPipeline (traits.rs)<br/>tool_call_fixer : le XML devient du JSON<br/>tool_call_sanitizer, tool_call_args_repair<br/>travaille toujours sur une réponse entière"]

    flux["flux/<br/>relais SSE au fil de l'eau, un émetteur par protocole<br/>le texte part aussitôt, les appels d'outils à la fin"]
    sortie_oai["streaming/openai/<br/>vers flux SSE OpenAI"]
    trad_sortie_anth["translate/<br/>OpenAI vers Anthropic"]
    sortie_anth["streaming/anthropic/<br/>vers flux SSE Anthropic"]
    trad_sortie_resp["translate/responses/<br/>OpenAI vers Responses"]
    sortie_resp["flux/responses/<br/>vers flux SSE Responses"]

    cli --> http
    dbeaver --> trad_resp --> http
    claude --> trad_anth --> http
    audio -->|multipart relayé tel quel, sans traduction| backend
    http -->|ChatCompletionRequest| backend
    backend -->|envoi via retry/, sauf RETRY_ENABLED=false| retry

    retry -->|flux SSE d'Albert, défaut| flux
    flux -->|SSE au fil de l'eau| cli & claude & dbeaver
    flux -->|réponse assemblée, à la fin du flux| pipeline
    pipeline -->|fin corrigée, rendue par le même émetteur| flux

    retry -->|réponse entière : stream=false, ou STREAM_ENABLED=false| pipeline
    pipeline -->|JSON OpenAI| cli
    pipeline -->|stream=true| sortie_oai --> cli
    pipeline --> trad_sortie_anth
    trad_sortie_anth -->|JSON Anthropic| claude
    trad_sortie_anth -->|stream=true| sortie_anth --> claude
    pipeline --> trad_sortie_resp -->|JSON Responses| dbeaver
    pipeline -->|stream=true| sortie_resp --> dbeaver

style dbeaver fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style claude fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style cli fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style audio fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style backend fill:#fcbcbc,stroke:#dc2626,stroke-width:2px,color:#7f1d1d
```
