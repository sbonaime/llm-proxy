# autostart_windows.ps1

Script d'installation et de mise à jour du démarrage automatique du proxy sur
Windows. Miroir de `service_linux.sh`.

Ce n'est pas un service Windows. Un exécutable console ne peut pas s'enregistrer
auprès du gestionnaire de services sans implémenter l'API Service Control
Manager, ce que llm-proxy ne fait pas. Le script passe donc par le
Planificateur de tâches, déclencheur à l'ouverture de session. Même résultat :
démarrage automatique par utilisateur, sans droits administrateur.

## Lancement

Double-cliquer sur `autostart_windows.cmd`. Le `.ps1` seul s'ouvrirait dans un
éditeur, et la politique d'exécution le bloquerait.

En ligne de commande :

```powershell
.\services\autostart_windows.ps1
```

Le script se replace tout seul à la racine du dépôt.

## Ce qu'il fait

Il compile le proxy en mode release, puis lit l'en-tête PE du binaire produit
pour vérifier qu'il correspond à l'architecture de la machine, AMD64 ou ARM64.
Toute autre architecture provoque un arrêt immédiat.

La suite dépend de l'existence de la tâche planifiée `llm-proxy` :

**La tâche existe déjà.** Le script l'arrête, copie le nouveau binaire, la
redémarre et affiche son état.

**La tâche n'existe pas.** Le script demande confirmation avant d'installer
quoi que ce soit. En cas de réponse négative, le binaire reste compilé mais
rien d'autre n'est touché. En cas d'accord, il crée
`%LOCALAPPDATA%\llm-proxy`, y copie `.env.example` sous le nom `.env` si aucun
fichier de configuration n'est présent, installe le binaire, enregistre la
tâche, puis la démarre.

## Après une première installation

Le fichier `%LOCALAPPDATA%\llm-proxy\.env` créé depuis l'exemple doit être
complété, en particulier la clé `ALBERT_API_KEY`. Redémarrer ensuite la tâche :

```powershell
Stop-ScheduledTask -TaskName llm-proxy
Start-ScheduledTask -TaskName llm-proxy
```

## Emplacements utilisés

| Chemin | Contenu |
|--------|---------|
| `%LOCALAPPDATA%\llm-proxy\llm-proxy.exe` | Binaire exécuté par la tâche |
| `%LOCALAPPDATA%\llm-proxy\.env` | Configuration du proxy |

La tâche elle-même n'est pas un fichier : elle vit dans le Planificateur de
tâches, sous le nom `llm-proxy`.

## Tâche planifiée installée

La tâche démarre à l'ouverture de session de l'utilisateur qui l'a installée,
sous son seul compte et sans élévation. Elle réessaie trois fois à une minute
d'intervalle après un échec, se lance en différé si l'heure prévue a été
manquée, et n'a aucune limite de durée d'exécution.

## Consulter le journal

Le proxy n'écrit aucun fichier de log, et la tâche n'a pas de console visible :
sa sortie est perdue. Deux moyens de la voir.

Poser `STATUS_ENABLED=true` dans le `.env`, puis ouvrir
<http://127.0.0.1:8080/log> pendant que la tâche tourne. Trois cents lignes.

Ou arrêter la tâche et lancer le binaire à la main :

```powershell
Stop-ScheduledTask -TaskName llm-proxy
cd $env:LOCALAPPDATA\llm-proxy
.\llm-proxy.exe
```

`RUST_LOG=debug` dans le `.env` donne le détail des requêtes.

## Commandes utiles

```powershell
Get-ScheduledTaskInfo -TaskName llm-proxy
Start-ScheduledTask -TaskName llm-proxy
Stop-ScheduledTask -TaskName llm-proxy
Unregister-ScheduledTask -TaskName llm-proxy -Confirm:$false
```

Le module `ScheduledTasks` n'a pas de `Restart-ScheduledTask` : il faut
enchaîner `Stop-` puis `Start-`.
