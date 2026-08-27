# autostart_windows.ps1

Installe le proxy en démarrage automatique Windows, ou met à jour son binaire.
Pendant de `service_linux.sh`.

Ce n'est pas un service Windows : un exécutable console ne peut pas s'inscrire
au gestionnaire de services sans implémenter l'API SCM. Le script passe par le
Planificateur de tâches, déclencheur à l'ouverture de session. Le résultat est
le même, sans droits administrateur.

## Lancement

Poser le `.ps1` et le `.cmd` à côté du binaire, dans l'archive de release
extraite, puis double-cliquer sur `autostart_windows.cmd`. Le `.ps1` seul
s'ouvrirait dans un éditeur, et la politique d'exécution le bloquerait.

Ou lui donner le chemin du binaire :

```powershell
.\services\autostart_windows.ps1 target\release\llm-proxy.exe
```

## Ce qu'il fait

Il refuse de continuer si le binaire ne correspond pas à l'architecture de la
machine, AMD64 ou ARM64.

Tâche déjà installée : arrêt, remplacement du binaire, question sur la
visibilité de la fenêtre, redémarrage.

Tâche absente : il demande confirmation, puis si la fenêtre du proxy doit
rester visible. Il crée ensuite `%LOCALAPPDATA%\llm-proxy`, y copie
`.env.example` sous le nom `.env` s'il le trouve, installe le binaire,
enregistre la tâche et la démarre.

## Après une première installation

Le script affiche en dernière ligne le chemin complet du `.env` et la commande
pour l'ouvrir. Y compléter `ALBERT_API_KEY`, puis :

```powershell
Stop-ScheduledTask -TaskName llm-proxy
Start-ScheduledTask -TaskName llm-proxy
Get-Process llm-proxy | Select-Object Id, StartTime
```

Le troisième appel est le contrôle : l'heure de démarrage doit être celle de
l'instant. Ni `LastTaskResult` ni une réponse HTTP ne disent si le redémarrage
a eu lieu. `Stop-ScheduledTask` ne termine que `wscript`, et une instance
laissée en place garderait le port 8080 en répondant 200, tâche marquée
réussie.

Les deux commandes sont nécessaires. La tâche est réglée sur
`MultipleInstances: IgnoreNew` : tant qu'elle est `Running`, un `Start` seul est
ignoré et rend pourtant un succès. Le `Stop` la fait retomber en `Ready`, ce qui
rend le `Start` effectif.

C'est le lancement de la tâche qui termine l'instance précédente, par un
`taskkill` placé dans le `.vbs`. Il vise le nom de l'exécutable : une instance
lancée à la main, hors tâche, est donc terminée elle aussi.

## Emplacements utilisés

| Chemin | Contenu |
|--------|---------|
| `%LOCALAPPDATA%\llm-proxy\llm-proxy.exe` | Binaire exécuté par la tâche |
| `%LOCALAPPDATA%\llm-proxy\.env` | Configuration du proxy |

La tâche n'est pas un fichier : elle vit dans le Planificateur, sous le nom
`llm-proxy`.

## Tâche planifiée installée

Démarrage à l'ouverture de session, sous le seul compte qui l'a installée et
sans élévation. Trois tentatives à une minute d'intervalle après un échec,
lancement différé si l'heure prévue a été manquée, pas de limite de durée.

La tâche reste en cours d'exécution tant que le proxy tourne, dans les deux
modes d'affichage : c'est ce qui permet le redémarrage après un plantage.

Fenêtre masquée, le défaut : la tâche lance le binaire par `wscript`, qui
n'ouvre pas de console, et le journal se lit sur la page `/log`. Fenêtre
visible : la console affiche le journal en direct, et la fermer arrête le
proxy.

Le script pose la question aux deux passages, création comme mise à jour :
relancer le `.cmd` suffit pour changer d'avis.

## Journal

Le proxy n'écrit aucun fichier de log, et la tâche n'a pas de console : sa
sortie est perdue. Deux moyens de la voir.

Poser `STATUS_ENABLED=true` dans le `.env`, puis ouvrir
<http://127.0.0.1:8080/log> pendant que la tâche tourne.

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

Le module `ScheduledTasks` n'a pas de `Restart-ScheduledTask` : enchaîner
`Stop-` puis `Start-`.
