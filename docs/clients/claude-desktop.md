# Claude Desktop

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

En mode "inférence tierce", Claude Desktop parle le format Anthropic
(`/v1/messages`) à une passerelle, ici le proxy, qui le traduit vers Albert.
Aucun compte Anthropic n'est nécessaire.

Version testée le 30 octobre 2026 : 4.4212.0, sous Linux (KDE neon).

Documentation officielle :
[Claude Desktop on 3P with an LLM gateway](https://claude.com/docs/third-party/claude-desktop/gateway).

## Installer sous Linux

Le paquet `claude-desktop` vise Ubuntu 22.04 ou Debian 12 et suivantes. Il
se télécharge sur [claude.com/download](https://claude.com/download). En ligne
de commande, passer par le dépôt apt d'Anthropic, car claude.ai bloque curl :

```bash
curl -fLO "https://downloads.claude.ai/claude-desktop/apt/stable/$(curl -s "https://downloads.claude.ai/claude-desktop/apt/stable/dists/stable/main/binary-$(dpkg --print-architecture)/Packages" | grep '^Filename: pool/main/c/claude-desktop/claude-desktop_' | sort -V | tail -n 1 | cut -d' ' -f2)"
sudo apt install ./claude-desktop_*.deb
```

Le paquet enregistre ce dépôt pour les mises à jour, sauf si
`/etc/default/claude-desktop` contient `CLAUDE_DESKTOP_ADD_REPO="false"`
avant l'installation.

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

## Noms des modèles

Claude Desktop n'accepte un identifiant que s'il contient `claude` ou
`anthropic` et aucun nom de modèle concurrent (`deepseek`, `gemma`, `qwen`,
`mistral`, `llama`, `gpt`...). D'où le préfixe `anthropic-albert/`, que le
proxy retire avant d'appeler Albert, avec ou sans
`ANTHROPIC_MODELES_PREFIXE`.

Claude Desktop refuse `deepseek-v4-flash` et `gemma-4-31b-it`, même
préfixés. Le proxy leur donne un autre nom par `ALIAS_MODELES`, dans son
`.env` :

```dotenv
ALIAS_MODELES=flash=deepseek-v4-flash,g4-31b=gemma-4-31b-it
```

Au démarrage, le proxy liste ces alias et signale une erreur de nom.

Anthropic a écrit ce filtre exprès : le mode passerelle vise les modèles
Claude. Une mise à jour de Claude Desktop peut le durcir.

## État mesuré

| Mode | Résultat |
|---|---|
| Code | fonctionne : flux relayé, réponse en 1,7 s sur `openweight-large` ; `flash` répond aussi |
| Cowork | bloqué sans accès à `/dev/kvm` |
| Chat | non testé |
| Appels d'outils | non testés |

Cowork tourne dans une machine virtuelle QEMU/KVM. Un message tapé sur
l'écran d'accueil va à Cowork : sans accès à `/dev/kvm`, Claude Desktop ne
l'envoie pas. Cette commande donne l'accès ; il faut ensuite se déconnecter
de la session de bureau puis se reconnecter :

```bash
sudo usermod -aG kvm $USER
```

Une session Code appelle `/v1/messages/count_tokens` une fois par outil ou
skill. Le proxy répond par estimation locale, sans interroger Albert.

## Limites

- Claude Desktop suppose 200 000 jetons de contexte pour un identifiant
  inconnu, alors que `openweight-large`, `deepseek-v4-flash` et
  `gemma-4-31b-it` en acceptent 131 072 et `openweight-medium` 128 000. Sa
  jauge affichait 32 % quand le proxy mesurait 48 % : le compactage arrivera
  trop tard. `openweight-ocr` n'accepte que 16 384 jetons, moins que le
  contexte de départ mesuré plus bas.
  `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, que pose le lanceur Claude Code, irait
  dans `~/.claude/settings.json` et toucherait aussi Claude Code en ligne de
  commande. `behavesAs` ne règle rien : il reprend la fenêtre du modèle
  Claude désigné.
- Le modèle répète le prompt système de Claude Code et se présente comme
  "Claude Opus 5.5".
- Une session Code charge `~/.claude` (CLAUDE.md, plugins, skills, serveurs
  MCP). Sur un poste très configuré, un "Bonjour" a coûté 63 832 jetons
  d'entrée.
- Code démarre en mode "Auto". Son classifieur coûte environ 25 000 jetons
  d'entrée par commande, voir
  [Claude Code](claude-code.md#le-mode-de-permission-auto).

## Bac à sable des sessions Code

Les commandes d'une session Code tournent dans un bac à sable (bubblewrap) :
le dossier personnel est en lecture seule, seuls le dossier de travail et
`$TMPDIR` acceptent l'écriture. Claude Desktop ignore
`dangerouslyDisableSandbox`.

Un outil qui écrit un cache sous `~` échoue donc. Le modèle tâtonne
jusqu'à rediriger `HOME` vers `$TMPDIR` : une vingtaine de commandes dans
un essai du 30 octobre 2026. Pour ouvrir l'écriture à un dossier, dans
`~/.claude/settings.json` :

```json
"sandbox": { "filesystem": { "allowWrite": ["~/chemin/du/cache"] } }
```

Non vérifié : que Claude Desktop applique ce réglage à ses sessions.
