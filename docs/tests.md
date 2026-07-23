# Tests

## Tester avec curl

### Test 1 : Correction d'une réponse mal formée (openweight-code)
```bash
./scripts-test/test_proxy.sh
```

Ce script teste la transformation XML vers JSON avec le modèle `openweight-code`.

### Test 2 : Passthrough d'une réponse bien formée (openweight-large)
```bash
./scripts-test/test_proxy_wellformed.sh
```

Ce script vérifie que le proxy ne modifie pas les réponses déjà correctes du modèle `openweight-large`.

### Exemple avec une requête curl manuelle
```bash
curl -X POST http://127.0.0.1:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "openweight-code",
    "messages": [
      {
        "role": "user",
        "content": "écris '\''hello'\'' dans hello.txt en utilisant les tools"
      }
    ],
    "tools": [{
      "type": "function",
      "function": {
        "name": "write_file",
        "description": "Crée un fichier",
        "parameters": {
          "type": "object",
          "properties": {
            "filename": {"type": "string"},
            "content": {"type": "string"}
          },
          "required": ["filename", "content"]
        }
      }
    }],
    "tool_choice": "auto"
  }'
```

## Tests unitaires
```bash
cargo test
```

Couvre :
- Sérialisation/désérialisation des structures OpenAI
- Parsing des tool calls (XML et `[TOOL_CALLS]`)
- Pipeline d'intercepteurs
- Logique de transformation
- Normalisation des URL (`joindre_url`)

## Tests d'intégration end-to-end
```bash
# Terminal 1 : Démarrer le proxy
cargo run

# Terminal 2 : Lancer les tests
./scripts-test/test_proxy.sh              # Test correction XML vers JSON
./scripts-test/test_proxy_wellformed.sh   # Test passthrough réponse correcte
```
