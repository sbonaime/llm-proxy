# LLM Proxy

_Brancher les agents et clients du marché sur les modèles de l'API Albert_

llm-proxy est un proxy HTTP local écrit en Rust. Il s'interpose entre les
clients OpenAI ou Anthropic et l'API Albert (Etalab).

> [!NOTE]
> Page de présentation : <https://jbousquie.codeberg.page/llm-proxy/>
>
> Documentation complète, en PDF : [docs/documentation.pdf](docs/documentation.pdf)
>

## Objectifs

- rester sous le quota d'Albert sans refus 429 : le sluicer retient la requête
  tant que la fenêtre d'une minute est pleine, le spreader retient la fin d'une
  réponse pour que le tour suivant, dont il prédit le coût, trouve sa place ;
- livrer au client les appels d'outils dans le JSON qu'il attend, quand le
  modèle les a écrits en XML ou dans le fil du texte ;
- corriger dans les requêtes ce qu'Albert refuserait, comme les identifiants
  d'appel d'outil ou un `max_tokens` trop grand ;
- traduire le format Anthropic vers OpenAI et retour, pour Claude Code.

```mermaid
%%{init: {"theme": "base", "themeVariables": {
  "primaryColor": "#ffffff",
  "primaryTextColor": "#1a1a2e",
  "primaryBorderColor": "#0400f5",
  "lineColor": "#0015ff",
  "textColor": "#1a1a2e",
  "clusterBkg": "#e1e1e1",
  "clusterBorder": "#5b5b5b",
  "edgeLabelBackground": "#ffffff",
  "fontSize": "14px"
}}}%%
flowchart TD
    cli["Client OpenAI<br/>Crush, OpenCode, QwenCode, Hermes, Vibe..."]
    web["Client Web OpenAI<br/>(CORS)"]
    claude["Client Anthropic<br/>Claude Code"]
    rag["Client RAG<br/>embeddings, rerank, collections"]
    trad["Traducteur<br/>Anthropic &harr; OpenAI"]
    coeur["Correcteur<br/>OpenAI API &harr; Albert API"]
    pages["Tableau de bord<br/>/status, /log, /chat"]

    subgraph proxy["LLM PROXY"]
        trad <--> coeur
        coeur <--> reg["Régulateur de débit <br/>sluicer, spreader"]
        relais["Relais"]
    end

    subgraph clients["Clients"]
    cli <--> coeur
    web <--> coeur
    claude <--> trad
    rag
    end

    rag <-->|embeddings, rerank| reg
    reg <--> albert["Albert API (Etalab)<br/>modèles IA"]
    rag <-->|collections, documents| relais

    subgraph Out["Sorties"]
    relais <--> albert
    coeur <-.-> pages
    end

linkStyle 5,7,8 stroke:#d97706,stroke-width:2px,color:#d97706
linkStyle 4 stroke:#16a34a,stroke-width:2px,color:#16a34a
style claude stroke:#16a34a,stroke-width:2px
style rag stroke:#d97706,stroke-width:2px

style proxy fill:#eeeeee,stroke:#0400f5,stroke-width:2px,color:#1a1a2e

style clients fill:#cccccc,stroke:#9ca3af,stroke-width:1px,color:#1a1a2e
style Out fill:#cccccc,stroke:#9ca3af,stroke-width:1px,color:#1a1a2e
```

## Ce que le proxy fait de plus

- Il sert tous les modèles d'Albert : conversation, vision, OCR, audio,
  embeddings et reclassement.
- Il parle Anthropic, OpenAI et Responses devant un seul backend, avec un repli
  par palier qui associe chaque modèle Claude demandé à un modèle Albert.
- Il garde sur le disque les embeddings et rerank déjà calculés : une
  réindexation des mêmes textes ne rappelle pas Albert.
- Il donne une vue locale de ce qui se passe : état, journal en direct, fenêtres
  de contexte réellement servies, consommation par client.
- Il apprend des réponses d'Albert les changements d'alias, de fenêtres et de
  quotas : le client n'a rien à reconfigurer.
- Il réessaie sur une panne 502 ou 503 d'Albert jusqu'à ce qu'Albert réponde ou
  que le client raccroche : une maintenance ne coupe pas la session en cours.

## Brancher un agent

Un agent fonctionne derrière le proxy si :

- il parle OpenAI, Anthropic ou l'API Responses, comme Claude Code, Crush,
  OpenCode, DBeaver, albert-atelier, Hermes ou Goose. Le proxy ne sert
  pas un client au protocole natif d'Ollama ou de Gemini ;
- il pointe sur `http://127.0.0.1:8080/v1` (SDK OpenAI) ou
  `http://127.0.0.1:8080` (SDK Anthropic). Le proxy remplace sa clé Albert par
  celle du `.env` ; si `PROXY_API_KEY` est posé, l'agent présente ce jeton ;
- il n'appelle que les routes du tableau ci-dessous. Toute autre route sous
  `/v1` répond 404.

Par défaut, le proxy n'écoute que sur la machine. Pour un agent installé
ailleurs, changez `PROXY_HOST` et posez `PROXY_API_KEY` : ça marche, mais nous
avons conçu le proxy pour un poste, une personne et ses agents.

## Endpoints

| endpoint | protocole | fonction |
|---|---|---|
| `/v1/chat/completions` | OpenAI | conversation, pour Vibe, OpenCode, QwenCode... |
| `/v1/responses` | OpenAI | API Responses, pour les clients qui ne parlent qu'elle (DBeaver 26 et suivants) |
| `/v1/messages` | Anthropic | conversation traduite vers OpenAI et retour, pour Claude Code |
| `/v1/messages/count_tokens` | Anthropic | estimation du nombre de jetons d'une requête |
| `/v1/audio/transcriptions` | OpenAI | transcription d'un fichier audio, relayée telle quelle |
| `/v1/models` | découverte | les modèles Albert disponibles |
| `/api/v1/models` | découverte | forme native de LM Studio : fenêtres de contexte et capacité vision, pour les clients qui ne les lisent pas sur `/v1/models` (Crush) |
| `/v1/me/info` | compte | les limites du compte Albert, relayées telles quelles |
| `/v1/me/usage` | compte | sa consommation, relayée telle quelle |
| `/v1/embeddings`, `/v1/rerank` | OpenAI, Albert | relayés par le régulateur, comme la conversation |
| `/v1/search` | RAG | relayé par le régulateur, sur la fenêtre d'`openweight-embeddings`, sans CORS |
| `/v1/collections`, `/v1/documents`, `/v1/chunks` | RAG | relayés tels quels, sans CORS ; les collections sont partagées par tous les clients du proxy |
| `/proxy/attente?model=X` | proxy | les attentes de quota en cours sur un modèle, toutes requêtes confondues, pour afficher un décompte ; `X` avec ou sans le préfixe `anthropic-albert/` |

## Tableau de bord

Avec `STATUS_ENABLED=true`, le proxy sert trois pages locales : son état
(`/`), un bac à sable (`/chat`) et le journal en direct (`/log`).

Un bouton du bandeau vérifie la version : au clic, après confirmation, le proxy
demande à Codeberg la dernière version publiée, sans jeton ni numéro de version
installée.

Dans la liste des modèles, le proxy marque `down` ceux qu'Albert refuse et
`online` ceux qui ont répondu ; un modèle jamais appelé reste sans marque.

Avec `ETAT_PERSISTANT=true`, les cumuls de la page survivent au redémarrage
dans `etat.json`, à côté du `.env` chargé. Pour les remettre à zéro, supprimer
ce fichier, proxy arrêté.

![Page d'état du proxy : douze cartes montrant ce que le régulateur de débit retient à l'instant, la saturation du quota par minute et son histogramme sur une demi-heure, le gain face à un branchement direct, les appels par agent puis par modèle, les fenêtres de contexte réellement servies, les corrections appliquées, les refus 429 et cooldowns, la fidélité de la traduction, les requêtes par endpoint, les réglages du proxy et l'empreinte du trafic servi](docs/images/page-etat-sombre.png)

## Démarrage

1. Créez une clé API Albert depuis <https://ia.numerique.gouv.fr/outils-ia/albert-api/>
   (bouton "Utilisez Albert API"), avec vos identifiants d'agent de l'État.
2. Téléchargez l'archive de votre système (Linux, Windows ou ARM64) sur la
   page des [releases](https://codeberg.org/jbousquie/llm-proxy/releases), puis
   décompressez-la.
3. Dans le dossier obtenu, copiez `.env.example` en `.env` et collez votre clé
   sur la ligne `ALBERT_API_KEY=`.
4. Lancez le proxy depuis ce dossier, où il cherche son `.env` : `./llm-proxy`
   sous Linux, `llm-proxy.exe` sous Windows. Le terminal affiche
   `Serveur démarré sur http://127.0.0.1:8080`.

Il reste à [brancher votre agent](#brancher-un-agent).

### Compiler plutôt que télécharger

```bash
git clone https://codeberg.org/jbousquie/llm-proxy.git
cd llm-proxy
cargo build --release
```

Il faut Rust 1.85 ou plus récent. Si `cargo build` refuse, installez Rust avec
[rustup](https://rustup.rs/) : le paquet `rustc` des distributions est souvent
en retard.

Préparez ensuite le `.env` à la racine du dépôt, comme à l'étape 3 plus haut,
puis lancez `./target/release/llm-proxy` depuis ce dossier.

Sur Nix, voir [docs/nix.md](docs/nix.md). Sur Guix : `guix install llm-proxy`.

## Documentation

- [Documentation générale](docs/documentation.pdf) (PDF) : installation,
  configuration, clients, corrections, architecture, sécurité. Source LaTeX
  dans `docs/documentation.tex`.
- Un guide par client dans [docs/clients/](docs/clients/) : Claude Code, Codex,
  Crush, DBeaver, DeepSeek Harness, Goose, Hermes Agent, jcode, Mistral Vibe,
  OpenCode, Pi, QwenCode.
- [Installation via Nix](docs/nix.md), avec le module home-manager
  [nix/README.md](nix/README.md).
- [Fiche de sécurité](docs/securite.md), [notes techniques](docs/notes-techniques.md),
  [tests](docs/tests.md). [.env.example](.env.example) commente chaque
  variable d'environnement, le PDF les récapitule.
- Lancement à l'ouverture de session : [service systemd](services/service_linux.md)
  sous Linux, [Planificateur de tâches](services/autostart_windows.md) sous
  Windows. Depuis un clone du dépôt : [service systemd](services/systemd-user/README.md).
- Historique et notes de version dans [CHANGELOG.md](CHANGELOG.md).
- [CONTRIBUTING.md](CONTRIBUTING.md) pour contribuer.

## Auteurs

- Jérôme Bousquié (ut-capitole)
- Olivier Booklage (ac-bordeaux)

## Licence

Licence Ouverte 2.0 (Etalab). Texte complet dans [LICENSE.md](LICENSE.md) et
sur <https://www.data.gouv.fr/pages/legal/licences/etalab-2.0>.

## Remerciements

- L'équipe Albert API de la DINUM (Rami El-Mnebhi, Tibo Pendino, Léo
  Guillaume) pour l'accès aux modèles open-weight et les échanges qui ont
  permis de créer le programme
- Pierre Gambarotto (CNRS) pour sa participation au développement et
  l'empaquetage Nix
- Raphaël Flores (INRAE) pour le code du plafond de sortie et le service
  systemd lancé depuis un clone
- Cayetano Santos pour l'empaquetage Guix
- Les bêta-testeurs, pour leurs retours sur le
  [salon Tchap du projet](https://www.tchap.gouv.fr/#/room/!aPAgGrEVfHkZrQigfP)
- La communauté Rust pour ses bibliothèques (Axum, Tokio, Reqwest)

## Projets connexes

- [albert-go](https://booklageolivier.forge.apps.education.fr/albert-go/) :
  application web qui interroge Albert depuis le navigateur, sur ordinateur ou
  téléphone, pour corriger, reformuler et traduire vos textes.
- [albert-correcteur](https://albert-ext-61360e.forge.apps.education.fr/) :
  extension Firefox, Thunderbird et Brave qui corrige et traduit dans les
  champs de saisie.
- [albert-board](https://booklageolivier.forge.apps.education.fr/albert-board/) :
  widget OpenBoard qui interroge Albert depuis le tableau de la classe.
- [albert-atelier](https://forge.apps.education.fr/booklageolivier/albert-atelier) :
  application qui initie collégiens, lycéens et enseignants à un usage encadré
  de l'IA, avec
  exercices, QCM, fiches de révision et cartes mentales générés par Albert.
- [llm-kit](https://codeberg.org/obook/llm-kit) : clé USB portable pour Windows
  qui embarque llm-proxy et les agents Crush, OpenCode et Cherry Studio, sans
  rien installer sur le poste.
  