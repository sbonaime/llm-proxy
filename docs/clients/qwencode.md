# QwenCode CLI

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

QwenCode ne découvre pas les modèles seul : déclarez ceux qui vous servent, sous leurs alias courts. La documentation générale donne la [liste des modèles Albert](../documentation.pdf) et leurs fenêtres de contexte.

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
         "contextWindowSize": 131072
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
         "contextWindowSize": 131072
       }
     }
   ]
 }
```
Puis choisissez le modèle avec la commande `/model` dans QwenCode.

`envKey` nomme la variable d'environnement où QwenCode lit la clé. Le proxy détient la vraie : donnez à `ALBERT_API_KEY` une valeur factice ou le jeton `PROXY_API_KEY` si le proxy en porte un.

> Note : le proxy relaie les statuts 429/5xx d'Albert et l'en-tête `Retry-After`. Il renvoie aussi son propre 429, avec `Retry-After`, quand un modèle est en cooldown. Le `maxRetries` de QwenCode relance donc ces requêtes.
