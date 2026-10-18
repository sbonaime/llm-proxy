# Service systemd utilisateur (dépôt local)

Lance et gère le proxy **depuis ce dépôt** : binaire
`target/release/llm-proxy`, configuration `.env` du dépôt, journal dans
journald.

Linux seulement : l'unité repose sur systemd, qui n'existe pas sur les autres
systèmes. Voir la section « Systèmes pris en charge ».

À ne pas confondre avec `services/service_linux.sh`, qui installe une copie du
binaire dans `~/.local/bin` et son `.env` dans `~/.local/share/llm-proxy` pour
un poste sans dépôt. Ici, rien n'est copié : le service pointe sur le dépôt,
une recompilation suffit donc à mettre le service à jour. Les deux unités
cohabitent : celle-ci s'appelle `llm-proxy-git.service`, l'autre
`llm-proxy.service`.

## Fichiers

| Chemin | Rôle |
|--------|------|
| `services/systemd-user/llm-proxy.service.in` | Gabarit d'unité |
| `services/systemd-user/install.sh` | Installe, met à jour, désinstalle |
| `~/.config/systemd/user/llm-proxy-git.service` | Unité générée, lue par systemd |

L'activation au démarrage passe par le lien
`~/.config/systemd/user/default.target.wants/llm-proxy-git.service`, posé par
`systemctl --user enable`.

L'unité générée porte la ligne `Généré par
services/systemd-user/install.sh`. `install.sh` refuse d'écraser un fichier
qui ne la porte pas, pour ne pas détruire une unité écrite à la main ou par
`service_linux.sh`.

## Installation

```bash
cargo build --release
./services/systemd-user/install.sh
```

Le script vérifie la plateforme, le binaire et le `.env`, génère l'unité,
l'active et la démarre, puis vérifie que le service tourne et que le port du
`.env` écoute. Code de sortie non nul si un contrôle échoue.

```bash
./services/systemd-user/install.sh --no-start    # active sans démarrer
./services/systemd-user/install.sh --uninstall   # arrête, désactive, retire
./services/systemd-user/install.sh --dir ~/conf  # .env dans un autre dossier
./services/systemd-user/install.sh --name llm-proxy-8061   # autre unité
```

Relancer `install.sh` sur un service actif régénère l'unité et redémarre :
c'est la procédure de mise à jour après édition du gabarit.

## Systèmes pris en charge

| Système | Voie |
|---------|------|
| Linux avec systemd | cette unité (`install.sh`) |
| Windows | `services/autostart_windows.ps1` |
| macOS | aucune unité fournie, binaire lancé à la main |

`install.sh` refuse de continuer hors Linux, ainsi que sur un Linux sans
systemd ou sans gestionnaire utilisateur joignable. Le refus nomme la voie de
remplacement.

## Configuration

Le binaire charge lui-même le `.env` du répertoire de travail (dotenvy,
`src/main.rs:35`). L'unité n'utilise donc pas `EnvironmentFile=` et ne duplique
aucune valeur : `PROXY_PORT`, `PROXY_HOST`, `STATUS_ENABLED` et le reste vivent
dans `.env`, une seule source.

Conséquence : c'est le port du `.env` qui écoute. Le script le lit pour
vérifier l'écoute, il ne l'impose pas et ne le modifie pas.

Modifier un réglage = éditer `.env`, puis :

```bash
systemctl --user restart llm-proxy-git.service
```

## Page d'état

`GET /status` n'est servi que si `STATUS_ENABLED=true` dans le `.env` ; le
défaut du binaire est `false` (`src/config/mod.rs:250`), et l'appel renvoie
alors 404. `install.sh` ne teste la page que lorsque le réglage est actif, et
le dit quand il ne l'est pas.

## Journal

Le service écrit dans journald, sans fichier intermédiaire :

```bash
journalctl --user -u llm-proxy-git.service -f
journalctl --user -u llm-proxy-git.service -n 50
```

Il n'y a donc aucun dossier à créer avant le démarrage, et aucune rotation à
prévoir : c'est journald qui borne le journal (`SystemMaxUse` dans
`/etc/systemd/journald.conf`). La page `/log` du proxy ne lit pas non plus ce
journal, elle sert son propre tampon mémoire (`src/http/etat/mod.rs:6`).

## Survie à la déconnexion et au redémarrage

```bash
loginctl enable-linger "$USER"
```

Sans linger, un service utilisateur s'arrête à la fermeture de session. Avec
linger et `WantedBy=default.target`, il démarre au démarrage de la machine.
`install.sh` le vérifie et prévient si linger est absent.

## Supervision

- `Restart=on-failure`, `RestartSec=5s` : un arrêt anormal relance le proxy, un
  `stop` demandé ne le relance pas.
- `StandardOutput=journal` : le journal suit le cycle de vie de l'unité sans
  dépendre d'un répertoire existant.
- `KillSignal=SIGTERM`, `TimeoutStopSec=20s` : le proxy exporte ses derniers
  spans OTLP avant de rendre la main.
- `ProtectSystem=strict` et `ProtectHome=read-only`, avec `ReadWritePaths` sur
  le répertoire de travail : le proxy écrit `etat.json`, `fenetre.json` et
  `cache-relais/`, et rien ailleurs.
- `PrivateTmp=true`, `NoNewPrivileges=true` : repris de
  `services/service_linux.sh`.

## Port déjà occupé

`install.sh` ne tue aucun processus. Si le port du `.env` est déjà en écoute
et que l'unité n'est pas active, il affiche le détenteur (`ss -tlnp`) et
s'arrête : c'est à l'administrateur d'arrêter l'autre instance. Tuer un
processus depuis le script serait doublement nuisible, l'arrêt propre sortant
en 0 et `Restart=on-failure` ne relançant donc pas le service.

## Seconde instance

Une instance par profil (ports 8061 et suivants) s'obtient avec un répertoire
de configuration par instance, puisque c'est le `.env` du répertoire de travail
qui porte la configuration :

```bash
./services/systemd-user/install.sh \
    --dir ~/llm-proxy-architect --name llm-proxy-architect
```

Le binaire reste celui du dépôt ; `--dir` ne contient que le `.env` et reçoit
les fichiers d'état de cette instance.
