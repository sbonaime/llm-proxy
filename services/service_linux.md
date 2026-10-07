# service_linux.sh

Installe le proxy en service systemd utilisateur, ou met à jour son binaire.

## Lancement

Poser le script à côté du binaire, dans l'archive de release extraite :

```bash
./service_linux.sh
```

Ou lui donner le chemin du binaire :

```bash
./services/service_linux.sh target/release/llm-proxy
```

## Ce qu'il fait

Il refuse de continuer si le binaire ne correspond pas à l'architecture de la
machine, x86_64 ou aarch64.

Service déjà installé : arrêt, remplacement du binaire, redémarrage.

Service absent : il demande confirmation, puis crée
`~/.local/share/llm-proxy`, y copie `.env.example` sous le nom `.env` s'il le
trouve, installe le binaire et l'unité systemd, puis démarre le service.

## Après une première installation

Compléter `~/.local/share/llm-proxy/.env`, en particulier `ALBERT_API_KEY`,
puis :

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

Le service démarre après l'ouverture de session et une fois le réseau
disponible. Il redémarre cinq secondes après un échec et tourne sous limites :
200 Mo de mémoire, 50 % d'un coeur, disque en lecture seule sauf
`~/.local/share/llm-proxy`, pas d'élévation de privilèges.

## Journal

Le proxy n'écrit aucun fichier de log, journald collecte sa sortie.

```bash
journalctl --user -u llm-proxy.service -f          # en direct
journalctl --user -n 50 -f -u llm-proxy.service    # avec les 50 dernières
journalctl --user -u llm-proxy.service -p err      # erreurs seules
journalctl --user -u llm-proxy.service --since today
```

`RUST_LOG=debug` dans le `.env` donne le détail des requêtes.

## Commandes utiles

```bash
systemctl --user status llm-proxy.service
systemctl --user restart llm-proxy.service
systemctl --user stop llm-proxy.service
systemctl --user disable --now llm-proxy.service
```
