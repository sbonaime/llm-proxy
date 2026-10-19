# Service systemd utilisateur (dépôt local)

Lance et gère le proxy **depuis ce dépôt** : binaire
`target/release/llm-proxy`, configuration `.env` du dépôt, journal dans
journald.

Linux seulement : l'unité repose sur systemd, qui n'existe pas sur les autres
systèmes. Voir la section "Systèmes pris en charge".

À ne pas confondre avec `services/service_linux.sh`, qui copie le binaire dans
`~/.local/bin` et son `.env` dans `~/.local/share/llm-proxy` pour un poste sans
dépôt. Ici, rien n'est copié : le service pointe sur le dépôt. Pour le mettre à
jour, recompiler puis redémarrer le service. Les deux unités cohabitent :
celle-ci s'appelle `llm-proxy-git.service`, l'autre `llm-proxy.service`.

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
./services/systemd-user/install.sh --name llm-proxy-bis      # autre unité
```

Relancer `install.sh` sur un service actif régénère l'unité et redémarre le
service : c'est ainsi qu'on applique une modification du gabarit.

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

Le binaire charge lui-même le `.env` du répertoire de travail (dotenvy).
L'unité n'utilise donc pas `EnvironmentFile=` et ne duplique aucune valeur :
`PROXY_PORT`, `PROXY_HOST`, `STATUS_ENABLED` et les autres réglages restent
dans le `.env`.

Le script y lit le port pour vérifier l'écoute, sans l'imposer ni le modifier.

Pour changer un réglage, éditer le `.env` puis :

```bash
systemctl --user restart llm-proxy-git.service
```

## Page d'état

`GET /status` répond 404 tant que le `.env` ne contient pas
`STATUS_ENABLED=true` (défaut : `false`). `install.sh` ne teste la page que si
le réglage est actif et le signale sinon.

## Journal

Le service écrit dans journald, sans fichier intermédiaire :

```bash
journalctl --user -u llm-proxy-git.service -f
journalctl --user -u llm-proxy-git.service -n 50
```

Aucun dossier n'est donc à créer avant le démarrage. La taille du journal
dépend de journald (`SystemMaxUse` dans `/etc/systemd/journald.conf`), sans
rotation à prévoir. La page `/log` du proxy ne lit pas ce journal : elle sert
son propre tampon (`telemetry::journal_web`).

## Survie à la déconnexion et au redémarrage

```bash
loginctl enable-linger "$USER"
```

Sans linger, un service utilisateur s'arrête à la fermeture de session. Avec
linger et `WantedBy=default.target`, il démarre avec la machine.
`install.sh` le vérifie et prévient si linger est absent.

## Supervision

- `Restart=on-failure`, `RestartSec=5s` : un arrêt anormal relance le proxy, un
  `stop` demandé ne le relance pas.
- `KillSignal=SIGTERM`, `TimeoutStopSec=20s` : le proxy exporte ses derniers
  spans OTLP avant de rendre la main.
- `ProtectSystem=strict` et `ProtectHome=read-only`, avec `ReadWritePaths` sur
  le répertoire de travail : le proxy y écrit `etat.json`, `fenetre.json` et
  `cache-relais/`, nulle part ailleurs.
- `PrivateTmp=true`, `NoNewPrivileges=true` : repris de
  `services/service_linux.sh`.

## Port déjà occupé

Si le port du `.env` est déjà en écoute et que l'unité n'est pas active,
`install.sh` affiche le détenteur (`ss -tlnp`) et s'arrête : à vous d'arrêter
l'autre instance. Le script ne tue aucun processus, car un processus arrêté
proprement sort en 0 et `Restart=on-failure` ne le relancerait pas.

## Seconde instance

Chaque instance a son répertoire de configuration, puisque le `.env` du
répertoire de travail porte le port et les autres réglages :

```bash
./services/systemd-user/install.sh \
    --dir ~/llm-proxy-architect --name llm-proxy-architect
```

Le binaire reste celui du dépôt ; `--dir` ne contient que le `.env` et reçoit
les fichiers d'état de cette instance.

Attention : Albert applique ses plafonds au compte, toutes clés confondues.
Deux instances sur le même compte se partagent ces plafonds, mais chacune
régule seule, sans voir ce que l'autre consomme. Ensemble, elles peuvent
dépasser le plafond par minute et recevoir des 429. Pour l'éviter, n'en faire
tourner qu'une par compte Albert.
