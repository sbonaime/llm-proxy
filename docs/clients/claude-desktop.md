# Claude Desktop

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

En mode "inférence tierce", Claude Desktop envoie ses requêtes au format
Anthropic (`/v1/messages`) au proxy, qui les traduit vers Albert. Aucun
compte Anthropic n'est nécessaire.

Version testée le 30 octobre 2026 : 4.4212.0, sous Linux. Installation sur
[claude.com/download](https://claude.com/download), documentation officielle :
[Claude Desktop on 3P with an LLM gateway](https://claude.com/docs/third-party/claude-desktop/gateway).

## Noms des modèles

Claude Desktop n'accepte un identifiant que s'il contient `claude` ou
`anthropic` et aucun nom de modèle concurrent (`deepseek`, `gemma`,
`qwen`...). D'où le préfixe `anthropic-albert/`, que le proxy retire, avec ou sans
`ANTHROPIC_MODELES_PREFIXE`. Une mise à jour de Claude Desktop peut durcir ce
filtre.

`deepseek-v4-flash` et `gemma-4-31b-it` restent refusés : le `.env` du proxy
leur donne un autre nom, `flash` et `g4-31b`.

```dotenv
ALIAS_MODELES=deepseek-v4-flash:flash,gemma-4-31b-it:g4-31b
```

## Configurer la passerelle

Fichier `llm-proxy.json`, dont Claude Desktop reprend le nom pour la
configuration :

```json
{
  "inferenceProvider": "gateway",
  "inferenceGatewayBaseUrl": "http://127.0.0.1:8080",
  "inferenceGatewayApiKey": "llm-proxy",
  "inferenceModels": [
    "anthropic-albert/openweight-large",
    "anthropic-albert/openweight-code",
    "anthropic-albert/openweight-medium",
    "anthropic-albert/openweight-small",
    "anthropic-albert/flash",
    "anthropic-albert/g4-31b",
    "anthropic-albert/openweight-ocr"
  ]
}
```

L'URL ne prend pas `/v1`. Le proxy ignore la clé, sauf avec `PROXY_API_KEY` :
y mettre ce jeton. Le premier modèle est celui des nouvelles sessions.

Pour l'importer :

1. *Aide > Dépannage > Activer le mode développeur...*
2. *Développeur > Configurer l'inférence tierce...*
3. Menu de la configuration, en haut à droite : *Importer la
   configuration...*
4. *Tester la connexion*, puis *Appliquer les modifications* et *Enregistrer
   et redémarrer*.

Pour revenir au compte Claude : se déconnecter, puis choisir la connexion avec
claude.ai (testé le 11 novembre 2026 avec la version 5.1231.2). Les
configurations importées restent dans `~/.config/Claude-3p/configLibrary/`.

## État mesuré

Une session Code fonctionne sur `openweight-large`, `flash` et `g4-31b`,
appels d'outils compris (31 octobre 2026). Cowork exige l'accès à
`/dev/kvm` (groupe `kvm`). Le mode Chat n'a pas été testé.

## Limites

- Claude Desktop suppose 200 000 jetons de contexte pour un modèle Albert, qui
  en accepte 128 000 à 131 072 : le compactage arrive trop tard.
  `openweight-ocr` (16 384 jetons) est trop petit pour une session Code.
- Une session Code charge `~/.claude` et démarre en mode "Auto" : contexte et
  consommation élevés, voir
  [Claude Code](claude-code.md#le-mode-de-permission-auto).
- Les commandes d'une session Code tournent dans un bac à sable où le dossier
  personnel est en lecture seule. `sandbox.filesystem.allowWrite`, dans
  `~/.claude/settings.json`, ouvre un dossier en écriture.
