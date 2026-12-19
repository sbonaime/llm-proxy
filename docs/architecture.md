# Architecture

Le trajet d'une requête, de son entrée dans le proxy à sa sortie, en deux
schémas : envoyer puis recevoir. La carte des modules et le pipeline
d'intercepteurs sont dans `documentation.pdf`, section "L'architecture".

Les autres routes ne suivent pas ces trajets : `/v1/messages/count_tokens` est
estimée sans appel à Albert, `/v1/me`, `/v1/limits` et `/v1/usage` sont relayées
telles quelles, `/v1/models`, `/status` et `/proxy/attente` sont servies par
le proxy.

## Envoyer

Chaque protocole est traduit vers OpenAI à l'entrée. Le portillon du sluicer est
le dernier arrêt avant Albert : la requête y attend que la fenêtre d'une minute
rouvre. L'audio ne passe ni par la traduction ni par le portillon, son multipart
part tel quel. Embeddings, rerank et search vont droit au portillon ; un
embeddings ou un rerank déjà servi repart du cache disque sans appel.
Collections et documents partent tels quels, comme l'audio.

```mermaid
flowchart LR
    cli["<strong>Client OpenAI, Client Web</strong><br/>POST /v1/chat/completions"]
    dbeaver["<strong>Client API Responses</strong><br/>DBeaver<br/>POST /v1/responses"]
    claude["<strong>Client Anthropic</strong><br/>Claude Code<br/>POST /v1/messages"]
    audio["<strong>Client de transcription</strong><br/>POST /v1/audio/transcriptions"]
    rag["<strong>Client RAG</strong><br/>/v1/embeddings, /v1/rerank, /v1/search<br/>/v1/collections, /v1/documents..."]

    trad_resp["translate/responses/<br/>Responses vers OpenAI"]
    trad_anth["translate/<br/>Anthropic vers OpenAI"]

    http["Cœur commun<br/>http + endpoints + routeur<br/>préfixe anthropic-albert/ retiré, ALIAS_MODELES résolu"]
    backend["<strong>Client Albert API Backend</strong><br/>client reqwest, authentification Bearer<br/>fold_inline_system -> system replié<br/>identifiants et pont tool -> user sur option"]
    sluicer["<strong>sluicer/ : le portillon</strong><br/>fenêtre glissante d'une minute par modèle<br/>coût prédit du tour précédent<br/>retient tant que la place n'est pas libre"]
    retry["retry::execute_with_retry<br/>classify : RPM, TPM, RPD, TPD<br/>throttle : cooldown par modèle<br/>backoff<br/>pannes 502 / 503 : reprise sans plafond"]
    albert(["Albert API"])

    cli --> http
    dbeaver --> trad_resp --> http
    claude --> trad_anth --> http
    http -->|ChatCompletionRequest| backend
    audio -->|multipart relayé tel quel| backend
    rag -->|embeddings, rerank, search| sluicer
    rag -->|collections, documents : tels quels| backend
    backend --> sluicer --> retry --> albert
    sluicer -->|RETRY_ENABLED=false : un seul essai| albert
    backend -->|transcription : ni portillon ni reprise| albert

style dbeaver fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style claude fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style cli fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style audio fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style rag fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style albert fill:#fcbcbc,stroke:#dc2626,stroke-width:2px,color:#7f1d1d
```

## Recevoir

Deux trajets, selon qu'Albert répond en flux ou d'un bloc. Le pipeline est le
même des deux côtés : il lit le texte de la réponse, y reconnaît un appel
d'outil écrit en XML, en DSML ou après un marqueur `[TOOL_CALLS]` et le rend
sous forme d'objet JSON, à la place que la spécification OpenAI lui donne. Le
spreader intervient lui aussi des deux côtés, mais pas au même moment.

En flux, `flux/` formate lui-même les octets avec l'émetteur du protocole
demandé. Le texte part aussitôt, sauf les quelques octets qui pourraient ouvrir
un appel d'outil écrit en texte (`flux/portillon.rs`). Les appels d'outils sont
retenus : le pipeline travaille sur une réponse entière, il ne voit donc la fin
qu'à la clôture et la rend par ce même émetteur.

D'un bloc, quand le client demande `stream=false` ou que `STREAM_ENABLED=false`,
la réponse passe d'abord par le pipeline. Elle repart en JSON ou par le
convertisseur SSE de son protocole si un flux a été demandé.

```mermaid
flowchart LR
    flux_src(["Albert : flux SSE"])
    flux["flux/<br/>accumule et retient<br/>les appels d'outils<br/>portillon.rs : retient un marqueur naissant"]
    pipe_f["<strong>InterceptorPipeline</strong><br/>l'appel d'outil écrit en texte<br/>devient du JSON"]
    emetteur["flux/openai/, flux/anthropic/,<br/>flux/responses/<br/>un émetteur par protocole"]
    client_f(["Client<br/>SSE au fil de l'eau"])

    spreader_f["<strong>sluicer/spreader</strong><br/>retient la fin le temps que<br/>la fenêtre rouvre pour le tour suivant"]

    flux_src --> flux
    flux -->|texte pur| emetteur
    flux -->|la fin, à la clôture| pipe_f -->|fin corrigée| emetteur
    emetteur -->|le texte, aussitôt| client_f
    emetteur -->|la fin| spreader_f -->|à la réouverture| client_f

    entiere_src(["Albert : réponse entière"])
    spreader_e["<strong>sluicer/spreader</strong><br/>retient la réponse entière,<br/>bornée par ce qui reste du budget"]
    pipe_e["<strong>InterceptorPipeline</strong> (traits.rs)<br/>l'appel d'outil écrit dans le texte de la réponse<br/>devient un objet JSON tool_calls<br/>tool_call_fixer : balises XML tool_call et function,<br/>marqueur [TOOL_CALLS] ou balises DSML<br/>tool_call_sanitizer : écarte les noms inexploitables<br/>tool_call_args_repair : répare les arguments tronqués"]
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

    entiere_src --> spreader_e --> pipe_e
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
style flux_src fill:#fcbcbc,stroke:#dc2626,stroke-width:2px,color:#7f1d1d
style entiere_src fill:#fcbcbc,stroke:#dc2626,stroke-width:2px,color:#7f1d1d
```
