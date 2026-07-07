# Notes techniques

## Limitations connues

- **HTTP uniquement** : Pas de HTTPS entre le CLI et le proxy (usage local)
- **Backends : Albert et Anthropic** : traduction vers l'API Albert (Étalab) par défaut, et passthrough optionnel vers l'API Anthropic pour les modèles Claude. Aucun autre fournisseur n'est prévu.
- **Endpoint Anthropic (`/v1/messages`)** :
  - Les `stop_sequences` envoyées par le client sont ignorées (la requête OpenAI du proxy ne porte pas de champ `stop`).
  - `/v1/messages/count_tokens` renvoie une estimation approximative (environ 4 caractères par token), Albert n'exposant pas de comptage exact.
  - Le streaming ré-émet la réponse complète en un seul bloc de contenu par `delta`, ce que Claude Code accepte.

## Support du streaming SSE

Le proxy convertit les réponses complètes en format SSE (Server-Sent Events) pour les clients qui demandent `stream: true`. La conversion est effectuée après l'application du pipeline d'intercepteurs, garantissant que les tool calls corrigés sont correctement streamés au format OpenAI.

**Processus de streaming :**
1. Le client envoie une requête avec `stream: true`
2. Le proxy force `stream: false` vers le backend pour obtenir une réponse complète
3. Les intercepteurs corrigent la réponse (conversion XML vers JSON)
4. La réponse corrigée est convertie en flux SSE
5. Le flux est envoyé au client avec les en-têtes appropriés

## Formats de tool calls XML supportés

Le proxy détecte et corrige automatiquement deux formats de tool calls XML :

### Format 1 : Avec wrapper `<tool_call>`

Certains modèles encapsulent la fonction dans une balise `<tool_call>` :

```xml
<tool_call>
<function=write_file>
<parameter=filename>toto.txt</parameter>
<parameter=content>Hello World</parameter>
</function>
</tool_call>
```

### Format 2 : Sans wrapper (OpenCode)

D'autres modèles (notamment OpenCode) omettent la balise wrapper et commencent directement par `<function=...>` :

```xml
<function=write>
<parameter=content>toto</parameter>
<parameter=filePath>/home/user/toto.txt</parameter>
</function>
```

**Détection automatique :** Le parseur détecte automatiquement le format utilisé et applique l'extraction appropriée :
- Si `<tool_call>` est présent : extraction par blocs `<tool_call>...</tool_call>`
- Sinon, si `<function=` est présent : extraction directe des blocs `<function=...></function>`

**Conversion en format OpenAI :**
Les deux formats sont convertis en structure JSON OpenAI standard :

```json
{
  "id": "call_xxxxxxxx",
  "type": "function",
  "function": {
    "name": "write_file",
    "arguments": "{\"filename\":\"toto.txt\",\"content\":\"Hello World\"}"
  }
}
```

Le proxy génère automatiquement des ID uniques au format `call_` suivi de 24 caractères hexadécimaux, conforme au format OpenAI.
