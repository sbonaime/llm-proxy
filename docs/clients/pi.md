# Pi

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

[Pi](https://pi.dev/docs/latest) parle OpenAI natif via `/v1/chat/completions`.

Version en place au 27 août 2026 : 0.84.2.

## Déclarer le provider

Une extension lit la liste des modèles sur le proxy au démarrage.

```bash
mkdir -p ~/.pi/agent/extensions
```

Sous Windows, le dossier est `%USERPROFILE%\.pi\agent\extensions`.

Dans le fichier `~/.pi/agent/extensions/llm-proxy.ts` :
```typescript
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

export default async function (pi: ExtensionAPI) {
  // display_name : l'alias nu, seul accepté par le backend. La route LM Studio
  // /api/v1/models est la seule à porter capabilities.vision.
  const reponse = await fetch("http://127.0.0.1:8080/api/v1/models");
  const { models } = await reponse.json();

  pi.registerProvider("llm-proxy", {
    name: "Albert (llm-proxy)",
    baseUrl: "http://127.0.0.1:8080/v1",
    apiKey: "none",
    api: "openai-completions",
    models: models.map((m) => ({
      id: m.display_name,
      name: m.display_name,
      contextWindow: m.max_context_length,
      maxTokens: 16384,
      reasoning: false,
      input: m.capabilities.vision ? ["text", "image"] : ["text"],
      cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
    })),
  });
}
```

## Choisir le provider et le modèle par défaut

Dans le fichier `~/.pi/agent/settings.json` :
```json
{
  "defaultProvider": "llm-proxy",
  "defaultModel": "openweight-medium"
}
```

`pi --list-models` affiche la liste retenue.

Non documenté à ce jour : `registerProvider` n'applique aucune valeur par
défaut, contrairement à `models.json`. Un `maxTokens` ou un `input` omis fait
échouer `pi --list-models` sur un `TypeError`.
