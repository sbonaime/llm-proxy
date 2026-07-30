# OpenCode CLI

## Déclarer le provider

Dans le fichier `.config/opencode/opencode.json`, dans l'objet `provider`, ajoutez les lignes suivantes :
```json
"ProxyLLM": {
  "npm": "@ai-sdk/openai-compatible",
  "name": "ProxyLLM Etalab",
  "options": {
    "baseURL": "http://127.0.0.1:8080/v1",
    "apiKey": ""
  },
  "models": {
    "openweight-large": {
      "name": "openweight-large",
      "limit": { "context": 131072, "output": 32768 }
    }
  }
}
},
"model": "ProxyLLM/openweight-large",
"tools": {
  "webSearch": true,
  "webFetch":  true
},
```

La clé `apiKey` reste vide : c'est le proxy qui détient la clé Albert. Le modèle de départ est `openweight-large` ; on bascule vers un autre avec la commande `/model`.

## Découvrir les modèles automatiquement

OpenCode ne découvre pas les modèles d'un provider `openai-compatible` : il n'affiche dans `/model` que ceux déclarés dans `opencode.json`. Chaque modèle qu'Albert ajoute (`openweight-code-2`, `openweight-ocr`...) reste donc invisible jusqu'à ce qu'on pense à l'inscrire dans le fichier.

Le plugin `opencode/albert-modeles.js` de ce dépôt s'en charge. Copiez-le dans le dossier des plugins d'OpenCode :

```bash
mkdir -p ~/.config/opencode/plugin
cp opencode/albert-modeles.js ~/.config/opencode/plugin/
```

Au démarrage, il interroge `GET /v1/models` du proxy et complète la liste des modèles du provider avec ce qu'Albert annonce, fenêtre de contexte comprise (le proxy relaie le champ `max_context_length`). Vérification :

```bash
opencode models ProxyLLM
```

Les modèles déclarés à la main dans `opencode.json` restent prioritaires sur ceux découverts, pour que vous puissiez y forcer un réglage particulier. Si le proxy est arrêté, la découverte est abandonnée au bout de deux secondes et seuls les modèles déclarés apparaissent : OpenCode démarre dans tous les cas.

Le plugin est lu au démarrage, comme la configuration : relancez OpenCode après l'avoir installé ou modifié. Le nom du provider qu'il complète est en tête du fichier (constante `PROVIDER`), à changer si vous n'appelez pas le vôtre `ProxyLLM`.

## Se connecter à Albert sans le proxy

L'équipe Albert publie une [configuration OpenCode](https://guides.ia.numerique.gouv.fr/albert-api/guides/ide) qui vise directement l'API, sans passer par le proxy. Elle déclare un seul modèle, `deepseek-v4-flash`, et lui passe l'option `chat_template_kwargs.thinking`.

Trois détails à corriger en la recopiant sous Linux. La clé y figure sous la forme `${API_KEY}`, qui n'est pas une syntaxe de substitution d'OpenCode : elle serait envoyée littéralement et l'API répondrait 401. Les formes reconnues sont `{env:ALBERT_API_KEY}` et `{file:~/chemin/vers/la/cle}`. La clé `shell` pointe vers Git Bash et ne concerne que Windows. Enfin la fenêtre déclarée, 131 072 jetons, est inférieure aux 393 216 qu'Albert annonce pour ce modèle : la garder fait compacter plus tôt, ce qui est le sens prudent, l'inverse exposant à un rejet.

Une différence à connaître si vous comparez les deux montages : cette configuration porte la clé d'API dans le fichier de configuration d'OpenCode, là où le proxy la garde dans son propre `.env`.

Les options de modèle, elles, traversent le proxy : les champs du corps de requête qu'il ne nomme pas lui-même sont transmis à Albert tels quels. `chat_template_kwargs` arrive donc à destination, ce qui se vérifie sur la réponse du modèle.

```bash
curl -s http://127.0.0.1:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{"model":"openweight-code-2","messages":[{"role":"user","content":"Combien font 2+2 ?"}],
       "max_tokens":300,"chat_template_kwargs":{"thinking":true}}'
```

Une réserve tout de même : le raisonnement renvoyé dans un champ de réponse propre au modèle (`reasoning`, relevé le 30 juillet 2026) n'est pas relayé, le proxy reconstruisant la réponse à partir des seuls champs qu'il connaît. Seule la réponse finale parvient au client.

## Réduire les questions et donner le contexte du projet

Sans réglage, OpenCode demande confirmation avant beaucoup d'actions et ne connaît pas les conventions de votre projet : il pose donc de nombreuses questions. Deux réglages, indépendants du proxy, y remédient.

### Charger les consignes du projet

OpenCode lit automatiquement un fichier `AGENTS.md` placé à la racine du dossier de travail (et dans ses dossiers parents). Vous y décrivez les conventions, chemins, commandes de build, etc., pour que le modèle démarre avec le contexte et arrête de le redemander.

Attention aux noms de fichiers : `CLAUDE.md` est une convention de Claude Code et `docs/PLAN.md` n'est lu par aucun outil. OpenCode ne charge que `AGENTS.md` et les fichiers listés dans la clé `instructions`. Pour charger d'autres fichiers, ajoutez-les à cette clé :

```json
"instructions": [
  "AGENTS.md"
],
```

Les chemins sont relatifs au dossier de travail ; la configuration s'applique donc à chaque projet qui contient ces fichiers.

### Autoriser les actions sans confirmation

Dans un dossier de confiance, la clé `permission` évite les confirmations répétées :

```json
"permission": {
  "edit": "allow",
  "bash": "allow",
  "webfetch": "allow"
},
```

Valeurs possibles : `allow` (agir sans demander), `ask` (demander) et `deny` (interdire). Pour `bash`, vous pouvez aussi associer des motifs de commandes à des actions distinctes si vous préférez rester prudent (autoriser certaines commandes, en faire confirmer d'autres).

Ces réglages sont lus au démarrage d'une session : relancez OpenCode après les avoir modifiés.
