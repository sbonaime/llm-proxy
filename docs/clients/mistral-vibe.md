# Mistral Vibe CLI

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Mistral Vibe ne découvre pas les modèles seul : déclarez ceux qui vous servent, sous leurs alias courts. La documentation générale donne la [liste des modèles Albert](../documentation.pdf) et leurs fenêtres de contexte.

Dans le fichier `.vibe/config.toml` :
```toml
[[providers]]
name = "llm-proxy"
api_base = "http://127.0.0.1:8080/v1"
api_style = "openai"
backend = "generic"

[[models]]
name = "openweight-large"
provider = "llm-proxy"
temperature = 0.2
input_price = 0.0
output_price = 0.0

[[models]]
name = "openweight-medium"
provider = "llm-proxy"
temperature = 0.2
input_price = 0.0
output_price = 0.0

[[models]]
name = "openweight-small"
provider = "llm-proxy"
temperature = 0.2
input_price = 0.0
output_price = 0.0

[[models]]
name = "openweight-code"
provider = "llm-proxy"
temperature = 0.2
input_price = 0.0
output_price = 0.0
```
Puis choisissez le modèle avec la commande `/model` dans Vibe.
