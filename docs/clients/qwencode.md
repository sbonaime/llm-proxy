# QwenCode CLI

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Déclarez les [modèles Albert disponibles](../documentation.pdf) qui vous servent, sous leurs alias courts, pour pouvoir basculer avec `/model`. L'exemple ci-dessous en déclare quatre ; la liste complète et les fenêtres de contexte figurent dans la documentation générale, ce client ne sachant pas les découvrir seul.

Dans le fichier `.qwen/settings.json`, ajoutez l'objet `"modelProviders"` dans l'objet principal :
```json
"modelProviders": {
   "openai": [
     {
       "id": "openweight-large",
       "name": "openweight-large",
       "envKey": "ALBERT_API_KEY",
       "baseUrl": "http://127.0.0.1:8080/v1",
       "generationConfig": {
         "timeout": 60000,
         "maxRetries": 3,
         "enableCacheControl": true,
         "contextWindowSize": 131072
       }
     },
     {
       "id": "openweight-medium",
       "name": "openweight-medium",
       "envKey": "ALBERT_API_KEY",
       "baseUrl": "http://127.0.0.1:8080/v1",
       "generationConfig": {
         "timeout": 60000,
         "maxRetries": 3,
         "enableCacheControl": true,
         "contextWindowSize": 128000
       }
     },
     {
       "id": "openweight-small",
       "name": "openweight-small",
       "envKey": "ALBERT_API_KEY",
       "baseUrl": "http://127.0.0.1:8080/v1",
       "generationConfig": {
         "timeout": 60000,
         "maxRetries": 3,
         "enableCacheControl": true,
         "contextWindowSize": 262144
       }
     },
     {
       "id": "openweight-code",
       "name": "openweight-code",
       "envKey": "ALBERT_API_KEY",
       "baseUrl": "http://127.0.0.1:8080/v1",
       "generationConfig": {
         "timeout": 60000,
         "maxRetries": 3,
         "enableCacheControl": true,
         "contextWindowSize": 262144
       }
     }
   ]
 }
```
Puis choisissez le modèle voulu (`openweight-large`, `openweight-medium`, `openweight-small` ou `openweight-code`) avec la commande `/model` dans QwenCode.

> Note : le proxy relaie désormais les vrais statuts 429/5xx d'Albert et l'en-tête `Retry-After`, donc le `maxRetries` de QwenCode déclenche un backoff effectif sur les rate-limits (auparavant, l'erreur générique 500 le rendait peu utile).
