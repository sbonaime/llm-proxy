# Mistral Vibe CLI

Déclarez les [modèles Albert disponibles](../../README.md#modèles-disponibles) qui vous servent, sous leurs alias courts, pour pouvoir basculer avec `/model`. L'exemple ci-dessous en déclare quatre ; la liste complète et les fenêtres de contexte sont dans le README, ce client ne sachant pas les découvrir seul.

Dans le fichier `.vibe/config.toml` :
```toml
[[providers]]
name = "ProxyLLM"
api_base = "http://127.0.0.1:8080/v1"
api_style = "openai"
backend = "generic"

[[models]]
name = "openweight-large"
provider = "ProxyLLM"
temperature = 0.2
input_price = 0.0
output_price = 0.0

[[models]]
name = "openweight-medium"
provider = "ProxyLLM"
temperature = 0.2
input_price = 0.0
output_price = 0.0

[[models]]
name = "openweight-small"
provider = "ProxyLLM"
temperature = 0.2
input_price = 0.0
output_price = 0.0

[[models]]
name = "openweight-code"
provider = "ProxyLLM"
temperature = 0.2
input_price = 0.0
output_price = 0.0
```
Puis choisissez le modèle voulu (`openweight-large`, `openweight-medium`, `openweight-small` ou `openweight-code`) avec la commande `/model` dans Vibe.
