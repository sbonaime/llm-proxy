# service_linux.sh

Script d'installation et de mise à jour du proxy en service systemd utilisateur
sur Linux.

## Lancement

```bash
./services/service_linux.sh
```

Le script se replace tout seul à la racine du dépôt, quel que soit le dossier
depuis lequel on l'appelle.

## Ce qu'il fait

Il commence par charger `~/.cargo/env` s'il existe, afin que `cargo` soit
trouvé même en exécution non interactive (SSH, cron), puis compile le proxy en
mode release et vérifie que le binaire produit correspond bien à
l'architecture de la machine, x86_64 ou aarch64. Toute autre architecture
provoque un arrêt immédiat.

La suite dépend de l'existence du service `llm-proxy.service` :

**Le service existe déjà.** Le script l'arrête, copie le nouveau binaire dans
`~/.local/bin/llm-proxy`, le redémarre et affiche son état.

**Le service n'existe pas.** Le script demande confirmation avant d'installer
quoi que ce soit. En cas de réponse négative, le binaire reste compilé mais
rien d'autre n'est touché. En cas d'accord, il crée
`~/.local/share/llm-proxy`, y copie `.env.example` sous le nom `.env` si aucun
fichier de configuration n'est présent, installe le binaire, écrit l'unité
systemd dans `~/.config/systemd/user/llm-proxy.service`, puis l'active et la
démarre.

## Après une première installation

Le fichier `~/.local/share/llm-proxy/.env` créé depuis l'exemple doit être
complété, en particulier la clé `ALBERT_API_KEY`. Redémarrer ensuite le
service :

```bash
systemctl --user restart llm-proxy.service
```

## Emplacements utilisés

| Chemin | Contenu |
|--------|---------|
| `~/.local/bin/llm-proxy` | Binaire exécuté par le service |
| `~/.local/share/llm-proxy/.env` | Configuration du proxy |
| `~/.config/systemd/user/llm-proxy.service` | Unité systemd |

## Unité systemd installée

Le service démarre après l'ouverture de session graphique et une fois le
réseau disponible, redémarre automatiquement après un échec avec cinq
secondes d'attente, et travaille sous plusieurs limites : 200 Mo de mémoire,
50 % d'un cœur, système de fichiers en lecture seule sauf
`~/.local/share/llm-proxy`, pas d'élévation de privilèges.

## Consulter le journal en direct

Le proxy n'écrit aucun fichier de log : sa sortie est collectée par journald.
Suivre le flux au fil de l'eau :

```bash
journalctl --user -u llm-proxy.service -f
```

Reprendre les cinquante dernières lignes avant de suivre la suite :

```bash
journalctl --user -n 50 -f -u llm-proxy.service
```

Ne garder que les erreurs, ou que ce qui a été émis depuis le début de la
journée :

```bash
journalctl --user -u llm-proxy.service -p err
journalctl --user -u llm-proxy.service --since today
```

Filtrer sur un motif, par exemple les réponses 429 d'Albert :

```bash
journalctl --user -u llm-proxy.service -f | grep 429
```

Le niveau de détail dépend de `RUST_LOG` dans
`~/.local/share/llm-proxy/.env` : passer à `debug` puis redémarrer le service
pour voir le détail des requêtes.

## Commandes utiles

```bash
systemctl --user status llm-proxy.service
systemctl --user restart llm-proxy.service
systemctl --user stop llm-proxy.service
systemctl --user disable --now llm-proxy.service
```
