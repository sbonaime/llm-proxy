# Service systemd utilisateur (dépôt local)

Lance et gère le proxy **depuis ce dépôt** : binaire
`target/release/llm-proxy`, configuration `.env` du dépôt, journal dans
`logs/llm-proxy-<port>.log`.

Linux seulement : l'unité repose sur systemd, qui n'existe pas sur les autres
systèmes. Voir la section « Systèmes pris en charge ».

À ne pas confondre avec `services/service_linux.sh`, qui installe une copie du
binaire dans `~/.local/bin` et son `.env` dans `~/.local/share/llm-proxy` pour
un poste sans dépôt. Ici, rien n'est copié : le service pointe sur le dépôt,
une recompilation suffit donc à mettre le service à jour.

## Fichiers

| Chemin | Rôle |
|--------|------|
| `services/systemd-user/llm-proxy.service.in` | Gabarit d'unité |
| `services/systemd-user/install.sh` | Installe, met à jour, désinstalle |
| `~/.config/systemd/user/llm-proxy.service` | Unité générée, lue par systemd |

L'activation au démarrage passe par le lien
`~/.config/systemd/user/default.target.wants/llm-proxy.service`, posé par
`systemctl --user enable`.

## Installation

```bash
cargo build --release
./services/systemd-user/install.sh
```

Le script vérifie la plateforme, le binaire et le `.env`, crée `logs/`, arrête
une éventuelle instance lancée à la main, génère l'unité, l'active et la
démarre, puis vérifie le port et `GET /status`. Code de sortie non nul si un
contrôle échoue.

```bash
./services/systemd-user/install.sh --no-start    # active sans démarrer
./services/systemd-user/install.sh --uninstall   # arrête, désactive, retire
./services/systemd-user/install.sh --port 8061   # force le port
./services/systemd-user/install.sh --dir ~/conf  # .env dans un autre dossier
./services/systemd-user/install.sh --name llm-proxy-8061   # autre unité
```

Relancer `install.sh` sur un service actif régénère l'unité et redémarre :
c'est la procédure de mise à jour après édition du gabarit.

## Systèmes pris en charge

| Système | Voie |
|---------|------|
| Linux, systemd >= 240 | cette unité (`install.sh`) |
| Windows | `services/autostart_windows.ps1` |
| macOS | aucune unité fournie, binaire lancé à la main |

`install.sh` refuse de continuer hors Linux, ainsi que sur un Linux sans
systemd ou trop ancien (l'option `StandardOutput=append:` exige systemd 240).
Le refus nomme la voie de remplacement.

## Configuration

Le binaire charge lui-même le `.env` du répertoire de travail (dotenvy,
`src/main.rs:35`). L'unité n'utilise donc pas `EnvironmentFile=` et ne duplique
aucune valeur : `PROXY_PORT`, `PROXY_HOST`, `STATUS_ENABLED` et le reste vivent
dans `.env`, une seule source.

Conséquence : c'est le port du `.env` qui écoute. `--port` ne sert qu'à nommer
le journal et à vérifier l'écoute ; s'il diverge du `.env`, la vérification
finale échoue et le message le dit.

Modifier un réglage = éditer `.env`, puis :

```bash
systemctl --user restart llm-proxy.service
```

## Journal

Le service écrit dans un fichier, en `append` :

```bash
tail -F logs/llm-proxy-8060.log
./logs-rotate.sh                 # copytruncate, compatible : même inode
```

systemd n'ouvre le fichier qu'au démarrage du service ; une rotation
copytruncate tronque en place, elle reste donc valable. La page `/log` du proxy
ne lit pas ce fichier, elle sert son tampon mémoire
(`src/http/etat/mod.rs:6`).

Le journal systemd ne porte que les messages de l'unité (démarrage, arrêt,
code de sortie) :

```bash
journalctl --user -u llm-proxy.service -n 50
```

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
- `StandardOutput=append:logs/<port>.log` : conserve le fichier, la rotation et
  `tail -F`.
- `KillSignal=SIGTERM`, `TimeoutStopSec=20s` : le proxy exporte ses derniers
  spans OTLP avant de rendre la main.
- `ProtectSystem=strict` et `ProtectHome=read-only`, avec `ReadWritePaths` sur
  le répertoire de travail : le proxy écrit `etat.json`, `fenetre.json`,
  `cache-relais/` et `logs/`, et rien ailleurs.
- `PrivateTmp=true`, `NoNewPrivileges=true` : repris de
  `services/service_linux.sh`.

## Seconde instance

Une instance par profil (ports 8061 et suivants) s'obtient avec un répertoire
de configuration par instance, puisque c'est le `.env` du répertoire de travail
qui porte la configuration :

```bash
./services/systemd-user/install.sh \
    --dir ~/llm-proxy-architect --name llm-proxy-architect
```

Le binaire reste celui du dépôt ; `--dir` ne contient que le `.env` et reçoit
les journaux et les fichiers d'état de cette instance.
