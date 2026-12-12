# Claude Agent ACP

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Le protocole [Agent Client Protocol](https://agentclientprotocol.com/get-started/introduction) (ACP) permet l'échange d'informations entre le serveur [Claude Agent ACP](https://github.com/agentclientprotocol/claude-agent-acp) et des éditeurs de code ou des IDE. Ce guide explique comment utiliser ce serveur avec `llm-proxy`.

Testé avec la version `0.117.0` dans [ce dépôt](https://github.com/agentclientprotocol/claude-agent-acp/releases/tag/v0.117.1) 
(`Claude Code 2.1.341` et `claude-agent-acp 0.117.0`).

Pour connecter Claude Agent ACP au proxy, exportez les mêmes variables d'environnement 
que pour Claude Code (voir `claude-code.md`) avant de démarrer le serveur.

```bash
# Lancer Claude Agent ACP
claude-agent-acp
```

## Lanceurs prêts à l'emploi

Il est possible d'exécuter Claude Agent ACP via un script de lancement, à l'instar de Claude Code (voir `claude-code.md`). Pour ce faire, copiez le script `./clients/claude-code/claude-albert.sh` vers `./clients/claude-code/claude-albert-acp.sh` et effectuez les modifications suivantes :

- Envoyer le message `echo "..."` vers la sortie d'erreur via `echo "..." >&2` (le traitement de la sortie d’erreur dépendra du client ACP).

- Remplacer le dernier appel à Claude Code

``` shell
claude --permission-mode manual --disallowedTools WebSearch "$@"
```

par l’exécution du serveur ACP

``` shell
claude-agent-acp "$@"
```

Le serveur ignore les variables `--permission-mode manual` et `--disallowedTools`. Ces paramètres doivent être configurés dans le fichier `~/.claude-acp/settings.json` en y ajoutant :

``` json
"permissions": { "deny": ["WebSearch"], "defaultMode": "default" },
```

Pour ce faire, il sera également nécessaire d'ajouter la ligne suivante :

    export CLAUDE_CONFIG_DIR="$HOME/.claude-acp"

au début du lanceur `./clients/claude-code/claude-albert-acp.sh`.

# Clients ACP

## agent-shell (Emacs)

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.
> Testé avec Emacs 31.1 et agent-shell 0.91.1.

[agent-shell](https://github.com/xenodium/agent-shell) fournit un client ACP pour Emacs, permettant la communication via le protocole ACP avec le serveur Claude Agent sans nécessiter d'émulateur de terminal.

Il suffit d'ajouter dans son `init.el` :

```elisp
(use-package agent-shell
  :commands agent-shell-anthropic-start-claude-code
  :config
  ;; (setenv "LLM_PROXY_URL" "http://127.0.0.1:8082")  ;si nécessaire
  (setenv "CLAUDE_CONFIG_DIR" (expand-file-name "~/.claude-acp"))
  (setq agent-shell-anthropic-claude-acp-command
        (list "~/chemin/vers/claude-albert-acp.sh")))
```

À noter qu’`agent-shell` affichera la sortie d’erreur dans la section "Notices", en précisant le modèle, la fenêtre et le seuil de compactage.
