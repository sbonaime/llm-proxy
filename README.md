# LLM Proxy

_Compatibilité entre les harnais agentiques et l'API Albert_

llm-proxy est un proxy HTTP local écrit en Rust. Il s'interpose entre un client
en ligne de commande et l'API Albert (Etalab) pour rendre les modèles Albert
utilisables par les clients agentiques du marché, qu'ils parlent le protocole
OpenAI ou le protocole Anthropic.

Il fait quatre choses :

- livrer au client les tool calls dans le JSON qu'il attend, quand le modèle
  les a écrits en XML ou dans le fil du texte ;
- adapter ses requêtes aux contraintes de validation d'Albert ;
- traduire le format Anthropic vers OpenAI et retour, pour Claude Code ;
- encaisser les dépassements de quota au lieu de les relayer aussitôt.

> [!NOTE]
> Page de présentation : <https://jbousquie.codeberg.page/llm-proxy/>
>
> Documentation complète, en PDF : [docs/documentation.pdf](docs/documentation.pdf)

## Fonctionnement

Les clients Anthropic passent par la traduction, les autres atteignent le
correcteur directement.

```mermaid
%%{init: {"theme": "forest", "themeVariables": {
  "primaryColor": "#ffffff",
  "primaryTextColor": "#1a1a2e",
  "primaryBorderColor": "#0400f5",
  "lineColor": "#e07bdf",
  "textColor": "#1a1a2e",
  "clusterBkg": "#e1e1e1",
  "clusterBorder": "#5b5b5b",
  "edgeLabelBackground": "#ffffff",
  "fontSize": "14px"
}}}%%
flowchart TD
    cli["Client OpenAI<br/>Vibe, OpenCode, QwenCode, Hermes..."]
    web["Client Web OpenAI<br/>(CORS)"]
    claude["Client Anthropic<br/>Claude Code"]
    trad["Traducteur<br/>Anthropic &lt;-&gt; OpenAI"]
    coeur["Correcteur<br/>OpenAI API &lt;-&gt; Albert API"]
    pages["Supervision<br/>/status, /log, /chat"]

    subgraph proxy["LLM PROXY"]
        trad <--> coeur
    end

    subgraph clients["Clients"]
    cli <--> coeur
    web <--> coeur
    claude <--> trad
    end

    coeur <--> albert["Albert API (Etalab)<br/>modèles openweight"]
    coeur <-.-> pages
```

Le proxy écoute par défaut sur `http://127.0.0.1:8080` et expose six endpoints,
trois pour le protocole OpenAI, trois pour le protocole Anthropic. Trois pages
locales s'y ajoutent avec `STATUS_ENABLED=true` : l'état du proxy, un bac à
sable et le journal en direct.

Il n'annonce que les modèles de conversation d'Albert. Les embeddings, le
reclassement et la transcription audio sont écartés de la liste.

La page d'état montre ce qui transite : consommation du quota par minute, débit
et latences par modèle, trafic par client, corrections appliquées et refus
essuyés.

![Page d'état du proxy : dix cartes montrant la saturation du quota par minute et son histogramme sur une demi-heure, les appels aboutis par modèle puis par client, les corrections appliquées, la fidélité de la traduction, les refus 429 et cooldowns, les requêtes par endpoint, les fenêtres de contexte connues, les réglages du proxy et le bilan face à un branchement direct](docs/images/page-etat-sombre.png)

## Démarrage

Téléchargez une archive Linux, Windows ou ARM64 sur la page des
[releases](https://codeberg.org/jbousquie/llm-proxy/releases), ou compilez :

```bash
git clone https://codeberg.org/jbousquie/llm-proxy.git
cd llm-proxy
cargo build --release
```

La compilation demande Rust 1.85 ou plus récent. Les paquets `rustc` des
distributions sont souvent en retard, Ubuntu 22.04 par exemple : installez la
chaîne d'outils avec [rustup](https://rustup.rs/) si `cargo build` refuse.

Il faut une clé API Albert. Posez-la dans un fichier `.env` à côté du binaire,
sur le modèle du `.env.example` fourni :

```bash
ALBERT_API_KEY=votre_clé_api_ici
```

Puis lancez `llm-proxy`, et pointez votre client sur l'adresse locale.

## Documentation

- [Documentation générale](docs/documentation.pdf) (PDF) : installation,
  configuration, clients, corrections, architecture, sécurité. Source LaTeX
  dans `docs/documentation.tex`.
- Un guide par client dans [docs/clients/](docs/clients/) : Claude Code, Codex,
  Crush, DBeaver, Hermes Agent, jcode, Mistral Vibe, OpenCode, Pi, QwenCode.
- [Fiche de sécurité](docs/securite.md), [notes techniques](docs/notes-techniques.md),
  [tests](docs/tests.md). Les variables d'environnement sont commentées une à
  une dans [.env.example](.env.example), et récapitulées dans le PDF.
- [CONTRIBUTING.md](CONTRIBUTING.md) pour contribuer.

## Auteurs

- Jérôme Bousquié (ut-capitole)
- Olivier Booklage (ac-bordeaux)

## Licence

Licence Ouverte 2.0 (Etalab). Texte complet dans [LICENSE.md](LICENSE.md), ou
sur <https://www.etalab.gouv.fr/licence-ouverte-open-licence/>.

## Remerciements

- L'équipe du Socle interministériel d'intelligence artificielle générative
  (SIIAG) pour l'accès aux modèles open-weight et les échanges ayant permis de
  créer le programme (Rami El-Mnebhi, Tibo Pendino)
- La communauté Rust pour ses librairies (Axum, Tokio, Reqwest)
- Pierre Gambarotto (CNRS) pour sa participation au développement
