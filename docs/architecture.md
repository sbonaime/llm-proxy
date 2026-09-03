# Architecture

Le trajet d'une requête, de son entrée dans le proxy à sa sortie. La carte des
modules et le pipeline d'intercepteurs sont dans `documentation.pdf`, chapitre
"Architecture".

```mermaid
flowchart TD
    cli["<strong>Client OpenAI, Client Web</strong><br/>POST /v1/chat/completions"]
    dbeaver["<strong>Client API Responses</strong><br/>DBeaver<br/>POST /v1/responses"]
    claude["<strong>Client Anthropic</strong><br/>Claude Code<br/>POST /v1/messages"]
    audio["<strong>Client de transcription</strong><br/>albert-atelier<br/>POST /v1/audio/transcriptions"]

    trad_resp["translate/responses/"]
    trad_anth["translate/<br/>Anthropic vers OpenAI"]

    http["Cœur commun<br/>http + endpoints + routeur"]
    backend["<strong>Client Albert API Backend</strong><br/>client reqwest, authentification Bearer<br/>sanitize_message -> identifiants raccourcis<br/>bridge_tool_to_user -> ordre des rôles"]
    retry["retry::execute_with_retry<br/>classify : RPM / RPD / TPD<br/>throttle : cooldown par modèle<br/>backoff<br/>pannes 502 / 503 : reprise sans plafond"]
    pipeline["InterceptorPipeline (traits.rs)<br/>ToolCallFixerInterceptor<br/>détecte le XML, parse tool_call<br/>transforme en JSON<br/>met à jour finish_reason"]

    flux["flux/<br/>relais SSE au fil de l'eau, un émetteur par protocole<br/>le texte part aussitôt, les appels d'outils à la fin"]
    sortie_oai["streaming/openai/<br/>conversion JSON vers flux SSE au format OpenAI"]
    sortie_anth["translate/ : OpenAI vers Anthropic<br/>streaming/anthropic/<br/>SSE au format Anthropic"]
    sortie_resp["translate/responses/ : OpenAI vers Responses<br/>flux/responses/<br/>SSE au format Responses"]

    cli --> http
    dbeaver --> trad_resp --> http
    claude --> trad_anth --> http
    audio -->|multipart relayé tel quel, sans traduction| backend
    http -->|ChatCompletionRequest| backend
    backend -->|envoi via retry/, sauf RETRY_ENABLED=false| retry
    retry -->|flux SSE d'Albert, défaut| flux
    retry -->|ChatCompletionResponse brute, STREAM_ENABLED=false| pipeline
    flux -->|réponse assemblée, à la fin du flux| pipeline
    flux -->|SSE au fil de l'eau| cli & claude & dbeaver
    pipeline -->|ChatCompletionResponse corrigée| sortie_oai
    pipeline --> sortie_anth
    pipeline --> sortie_resp
    sortie_oai -->|JSON ou flux SSE OpenAI| cli
    sortie_anth -->|JSON ou flux SSE Anthropic| claude
    sortie_resp -->|JSON ou flux SSE Responses| dbeaver

style dbeaver fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style claude fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style cli fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style audio fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style backend fill:#fca5a5,stroke:#dc2626,stroke-width:2px,color:#7f1d1d
```
