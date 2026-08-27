# OpenCode CLI

Testé avec OpenCode 1.18.23 le 27 août 2026.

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

La clé `apiKey` reste vide : c'est le proxy qui détient la clé Albert. Si le proxy porte `PROXY_API_KEY`, mettre ce jeton ici. Le modèle de départ est `openweight-large` ; on bascule vers un autre avec la commande `/model`.

## Découvrir les modèles automatiquement

OpenCode ne découvre pas les modèles d'un provider `openai-compatible` : il n'affiche dans `/model` que ceux déclarés dans `opencode.json`. Chaque modèle qu'Albert ajoute (`openweight-ocr`, `deepseek-v4-flash`...) reste donc invisible jusqu'à ce qu'on pense à l'inscrire dans le fichier.

Le plugin `clients/opencode/albert-modeles.js` de ce dépôt s'en charge. Copiez-le dans le dossier des plugins d'OpenCode :

```bash
mkdir -p ~/.config/opencode/plugin
cp clients/opencode/albert-modeles.js ~/.config/opencode/plugin/
```

Au démarrage, il interroge `GET /v1/models` du proxy et complète la liste des modèles du provider avec ce qu'Albert annonce, fenêtre de contexte comprise (le proxy relaie le champ `max_context_length`). Vérification :

```bash
opencode models ProxyLLM
```

Ce qui est écrit à la main l'emporte, mais champ par champ : une entrée partielle ajoute son réglage sans perdre le nom ni la fenêtre que la découverte apporte. C'est ainsi qu'on active le raisonnement sur les modèles qui le gèrent, en deux lignes et sans rien recopier :

```json
"models": {
  "deepseek-v4-flash": { "reasoning": true },
  "openweight-large": { "reasoning": true }
}
```

Ce drapeau est ce qui fait apparaître le réglage d'effort dans OpenCode. Il faut le déclarer soi-même : `/v1/models` donne l'identifiant, les alias, le type, la date, le propriétaire, la fenêtre de contexte et les coûts, pas les capacités du modèle. Le proxy relaie ce qu'il reçoit et n'invente rien.

Attention en revanche à ne pas le déclarer partout. Sondage du 27 août 2026 :

- `openweight-large` et `deepseek-v4-flash` renvoient un champ `reasoning`.
- `openweight-code` accepte l'option mais ne renvoie jamais ce champ, ni avec `thinking` ni avec `enable_thinking`. Il sert Qwen3-Coder, qui ne raisonne pas. Lui déclarer `reasoning: true` affiche un réglage d'effort sans effet.
- `openweight-medium` et `openweight-small` répondent 400, `chat_template is not supported for Mistral tokenizers`.

Le proxy transmet les champs qu'il ne connaît pas, donc ce 400 arrive tel quel au client. Une requête vers un modèle Mistral portant cette option échoue, là où l'ancien proxy l'aurait ignorée en silence.

Si le proxy est arrêté, la découverte est abandonnée au bout de deux secondes et seuls les modèles déclarés apparaissent : OpenCode démarre dans tous les cas.

> [!TIP]
> La clé `contextWindow`, que la version précédente de cette page utilisait, n'existe pas dans le schéma d'OpenCode : une entrée qui la porte se retrouve avec une fenêtre nulle et le client ne sait plus quand compacter. La forme attendue est `limit: { context, output }`. Le plus simple reste de laisser la découverte fournir ces valeurs. Pour vérifier ce qu'OpenCode a retenu : `curl -s http://127.0.0.1:4096/config/providers` sur un `opencode serve --port 4096`.

Le plugin est lu au démarrage, comme la configuration : relancez OpenCode après l'avoir installé ou modifié. Le nom du provider qu'il complète est en tête du fichier (constante `PROVIDER`), à changer si vous n'appelez pas le vôtre `ProxyLLM`.

## Se connecter à Albert sans le proxy

L'équipe Albert publie une [configuration OpenCode](https://guides.ia.numerique.gouv.fr/albert-api/guides/ide) qui vise directement l'API, sans passer par le proxy. Elle déclare un seul modèle, `deepseek-v4-flash`, et lui passe l'option `chat_template_kwargs.thinking`.

Trois détails à corriger en la recopiant sous Linux. La clé y figure sous la forme `${API_KEY}`, qui n'est pas une syntaxe de substitution d'OpenCode : elle serait envoyée littéralement et l'API répondrait 401. Les formes reconnues sont `{env:ALBERT_API_KEY}` et `{file:~/chemin/vers/la/cle}`. La clé `shell` pointe vers Git Bash et ne concerne que Windows. Enfin la fenêtre déclarée, 131 072 jetons, est inférieure aux 524 288 qu'Albert annonce pour ce modèle : la garder fait compacter plus tôt, ce qui est le sens prudent, l'inverse exposant à un rejet.

Une différence à connaître si vous comparez les deux montages : cette configuration porte la clé d'API dans le fichier de configuration d'OpenCode, là où le proxy la garde dans son propre `.env`.

Les options de modèle, elles, traversent le proxy : les champs du corps de requête qu'il ne nomme pas lui-même sont transmis à Albert tels quels. `chat_template_kwargs` arrive donc à destination, ce qui se vérifie sur la réponse du modèle.

```bash
curl -s http://127.0.0.1:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{"model":"deepseek-v4-flash","messages":[{"role":"user","content":"Combien font 2+2 ?"}],
       "max_tokens":300,"chat_template_kwargs":{"thinking":true}}'
```

Le raisonnement renvoyé par le modèle est relayé au client depuis la version 0.6.0. Il arrive sous le champ `reasoning` (relevé le 30 juillet 2026) ou `reasoning_content` selon le moteur ; le proxy lit les deux et transmet celui qui est renseigné. Auparavant la réponse était reconstruite à partir des seuls champs connus du proxy, et seule la réponse finale parvenait au client.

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
