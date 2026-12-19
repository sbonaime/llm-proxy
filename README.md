# LLM Proxy

_Brancher les agents et clients du marché sur les modèles de l'API Albert_

llm-proxy est un proxy HTTP local en Rust, écrit par Olivier Booklage (ac-bordeaux) et Jérôme Bousquié (ut-capitole).

Il s'interpose entre les clients OpenAI ou Anthropic et l'API Albert (Etalab).

> [!NOTE]
> Page de présentation : <https://jbousquie.codeberg.page/llm-proxy/>
>
> Documentation complète en PDF : [docs/documentation.pdf](docs/documentation.pdf)
>

## Objectifs

- rester sous le quota d'Albert sans refus 429 : le sluicer retient la requête
  tant que la fenêtre d'une minute est pleine, le spreader retient la fin d'une
  réponse pour que le tour suivant, dont il prédit le coût, trouve sa place ;
- livrer au client les appels d'outils dans le JSON qu'il attend, quand le
  modèle les a écrits en XML ou dans le fil du texte ;
- corriger dans les requêtes ce qu'Albert refuserait, comme un message
  `system` en cours de conversation ou un `max_tokens` trop grand ;
- traduire le format Anthropic vers OpenAI et retour, pour Claude Code et Claude Desktop.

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
  "fontSize": "11px"
}, "flowchart": {"nodeSpacing": 35, "rankSpacing": 25, "padding": 8}, "themeCSS": "marker[id$=pointStart-margin__16a34a] polygon { fill: #16a34a; } marker[id$=pointStart-margin__d97706] polygon { fill: #d97706; }"
}}%%
flowchart TD
    cli["<b>Client OpenAI</b><br/><i>OpenCode, Crush, QwenCode, Hermes, jcode...</i>"]
    web["<b>Client Web OpenAI</b><br/><i>(CORS)</i>"]
    claude["<b>Client Anthropic</b><br/><i>Claude Desktop<br/>Claude Code</i>"]
    rag["<b>Client RAG</b><br/><i>embeddings, rerank, collections</i>"]
    trad["<b>Traducteur</b><br/>Anthropic &harr; OpenAI"]
    coeur["<b>Correcteur</b><br/>OpenAI API &harr; Albert API"]
    etat["<b>Tableau de bord</b><br/>http://127.0.0.1:8080"]

    subgraph proxy["<br/><b>LLM PROXY</b><br/>http://127.0.0.1:8080/v1"]
        trad <--> coeur
        coeur <--> reg["<b>Régulateur de débit</b><br/>sluicer, spreader"]
        relais["<b>Relais</b>"]
    end

    subgraph clients["Clients"]
    cli <--> coeur
    web <--> coeur
    claude <--> trad
    rag
    end

    rag <-->| &nbsp; embeddings, rerank &nbsp;| reg
    reg <--> albert["<b>Albert API (Etalab)</b><br/>modèles IA"]
    rag <-->| &nbsp; collections, documents &nbsp; | relais

    subgraph Out["Sorties"]
    relais <--> albert
    coeur <-.-> etat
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
ailleurs, changez `PROXY_HOST` et posez `PROXY_API_KEY` : c'est possible, mais
nous avons conçu le proxy pour un poste, une personne et ses agents.

La configuration agent par agent est dans [docs/clients/](docs/clients/).

## Endpoints

| endpoint | protocole | fonction |
|---|---|---|
| `/v1/chat/completions` | OpenAI | conversation, pour Vibe, OpenCode, QwenCode... |
| `/v1/responses` | OpenAI | API Responses, pour les clients qui ne parlent qu'elle (DBeaver 26 et suivants) |
| `/v1/messages` | Anthropic | conversation traduite vers OpenAI et retour, pour Claude Code et Claude Desktop |
| `/v1/messages/count_tokens` | Anthropic | estimation du nombre de jetons d'une requête |
| `/v1/audio/transcriptions` | OpenAI | transcription d'un fichier audio, relayée telle quelle |
| `/v1/models`, `/v1/models/{nom}` | découverte | les modèles Albert disponibles, tous ou un seul |
| `/api/v1/models` | découverte | forme native de LM Studio : fenêtres de contexte et capacité vision, pour les clients qui ne les lisent pas sur `/v1/models` (Crush) |
| `/v1/me`, `/v1/me/info` | compte | le titulaire du compte Albert |
| `/v1/limits` | compte | ses plafonds, par modèle |
| `/v1/usage`, `/v1/me/usage` | compte | sa consommation, relayée telle quelle |
| `/v1/embeddings`, `/v1/rerank` | OpenAI, Albert | relayés par le régulateur, comme la conversation |
| `/v1/search` | RAG | relayé par le régulateur, sur la fenêtre d'`openweight-embeddings`, sans CORS |
| `/v1/collections`, `/v1/documents` | RAG | relayés tels quels, sans CORS ; les collections sont partagées par tous les clients du proxy |
| `/proxy/attente?model=X` | proxy | les attentes de quota en cours sur un modèle, toutes requêtes confondues, pour afficher un décompte ; `X` est un nom de modèle (préfixé ou non par `anthropic-albert/`) ou un alias d'`ALIAS_MODELES` |

## Tableau de bord

Avec `STATUS_ENABLED=true`, le proxy sert trois pages locales : son état
(`/`), un bac à sable (`/chat`) et le journal en direct (`/log`).

Un bouton du bandeau vérifie la version : au clic, après confirmation, le proxy
demande à Codeberg la dernière version publiée, sans jeton ni numéro de version
installée.

Dans la liste des modèles, le proxy marque `down` ceux qu'Albert refuse et
`online` ceux qui ont répondu ; un modèle jamais appelé reste sans marque.

Avec `ETAT_PERSISTANT=true`, les cumuls de la page survivent au redémarrage
dans `etat.json`, à côté du `.env` chargé. Pour les remettre à zéro, supprimez
ce fichier, proxy arrêté.

![Vue directe de la page d'état, sous six agents actifs : le régulateur de débit qui fait attendre 25 requêtes, le quota de la minute avec son histogramme et une alerte à 92 % du plafond, la consommation du compte modèle par modèle en jetons et en requêtes par minute, les appels aboutis par modèle, les fenêtres de contexte connues et les appels par agent](docs/images/page-etat-sombre.png)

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
5. Pour lancer le proxy à l'ouverture de session, suivez la section
   "Démarrer le proxy avec la session" de la
   [documentation](docs/documentation.pdf).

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

### Si le proxy ne joint pas Albert

Certains réseaux coupent les connexions du proxy vers Albert alors que curl
passe : le journal affiche `Connection reset by peer (os error 104)` et
`/v1/models` ne liste aucun modèle. Un pare-feu ou un boîtier d'inspection TLS
rejette alors le premier message TLS du proxy. Le proxy le signale une fois
au démarrage.

Changez de réseau ou compilez le proxy avec la pile TLS du système (OpenSSL
sous Linux, Secure Transport sous macOS, SChannel sous Windows) :

```bash
cargo build --release --features reqwest/native-tls
```

Sous Linux, le binaire obtenu dépend alors d'OpenSSL. Détails dans
le ticket [#90](https://codeberg.org/jbousquie/llm-proxy/issues/90).

## Ce qu'on s'engage à maintenir

- Les routes du tableau ci-dessus. Une route d'Albert qui n'y est pas est
  relayée à la demande, ouvrir un ticket.
- Les clients de [docs/clients/](docs/clients/). Avant chaque release, ceux
  installés sur le poste reçoivent un appel d'outil par le proxy
  (`scripts-test/avant-release/clients.sh`).
- Des binaires Linux x86_64, Linux ARM64 et Windows x86_64 à chaque release.
  Pas de macOS : compiler soi-même.
- Le suivi des changements d'Albert : modèles, plafonds, format des réponses.
  Une veille quotidienne lit son API et prévient quand le code doit changer.

Pas prévu : `/v1/completions`, Albert ne la sert pas. Avant la 1.0.0, les
variables du `.env` et le JSON de `/status` peuvent encore changer, le
CHANGELOG le dit à chaque fois.

## Documentation

- [Documentation générale](docs/documentation.pdf) (PDF) : installation,
  configuration, clients, corrections, architecture, sécurité. Source LaTeX
  dans `docs/documentation.tex`.
- Un guide par client dans [docs/clients/](docs/clients/) : Claude Code,
  Claude Desktop, Codex, Crush, DBeaver, DeepSeek Harness, Goose, Hermes
  Agent, jcode, Mistral Vibe, OpenCode, Pi, QwenCode, VS Code, whisper.el.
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

- Olivier Booklage (ac-bordeaux)
- Jérôme Bousquié (ut-capitole)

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

- [albert-go](https://obook.github.io/albert-go/) :
  application web qui interroge Albert depuis le navigateur, sur ordinateur ou
  téléphone, pour corriger, reformuler et traduire vos textes.
- [albert-correcteur](https://obook.github.io/albert-correcteur/) :
  extension Firefox, Thunderbird et Brave qui corrige et traduit dans les
  champs de saisie.
- [albert-board](https://booklageolivier.forge.apps.education.fr/albert-board/) :
  widget OpenBoard qui interroge Albert depuis le tableau de la classe.
- [llm-kit](https://codeberg.org/obook/llm-kit) : kit clé USB portable pour Windows
  qui embarque llm-proxy et les agents Crush, OpenCode et Cherry Studio, sans
  rien installer sur le poste.
  
