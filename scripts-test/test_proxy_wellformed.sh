#!/usr/bin/env bash
#
# test_proxy_wellformed.sh -- vérifie que le proxy ne touche pas une réponse
# déjà correcte. openweight-large rend ses tool_calls en JSON valide.
#
# Auteur : O. Booklage
# Date : Septembre 2026
# Licence : MIT
#
set -euo pipefail

PROXY_URL="http://localhost:8080/v1/chat/completions"

echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "  Test: Réponse déjà bien formée (openweight-large)"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"

# Requête avec tool calling vers openweight-large (retourne du JSON correct)
RESPONSE=$(curl -s -X POST "$PROXY_URL" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "openweight-large",
    "messages": [
      {
        "role": "user",
        "content": "écris le mot '\''toto'\'' dans un fichier toto.txt à créer dans le répertoire courant"
      }
    ],
    "tools": [
      {
        "type": "function",
        "function": {
          "name": "write_file",
          "description": "Crée ou écrit dans un fichier local",
          "parameters": {
            "type": "object",
            "properties": {
              "filename": {
                "type": "string",
                "description": "Le nom du fichier, ex: toto.txt"
              },
              "content": {
                "type": "string",
                "description": "Le contenu à inscrire dans le fichier"
              }
            },
            "required": ["filename", "content"]
          }
        }
      }
    ],
    "tool_choice": "auto"
  }')

echo ""
echo "➤ Réponse reçue:"
echo "$RESPONSE" | jq '.'

# Extraire les infos de la réponse
CONTENT=$(echo "$RESPONSE" | jq -r '.choices[0].message.content')
TOOL_CALLS=$(echo "$RESPONSE" | jq '.choices[0].message.tool_calls')
TOOL_CALLS_COUNT=$(echo "$TOOL_CALLS" | jq 'length')
FINISH_REASON=$(echo "$RESPONSE" | jq -r '.choices[0].finish_reason')
HAS_XML=$(echo "$CONTENT" | grep -c "<tool_call>" || true)

echo ""
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "  Vérifications"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"

SUCCESS=true

# Vérifier que tool_calls est présent et correctement structuré
if [ "$TOOL_CALLS_COUNT" -gt 0 ]; then
    echo "✓ Nombre de tool_calls: $TOOL_CALLS_COUNT"
else
    echo "✗ Aucun tool_call détecté"
    SUCCESS=false
fi

# Vérifier que finish_reason est "tool_calls"
if [ "$FINISH_REASON" == "tool_calls" ]; then
    echo "✓ finish_reason: tool_calls"
else
    echo "✗ finish_reason: $FINISH_REASON (attendu: tool_calls)"
    SUCCESS=false
fi

# Vérifier que content est null ou vide (pas de XML)
if [ "$CONTENT" == "null" ] || [ -z "$CONTENT" ]; then
    echo "✓ content: null (correct)"
else
    echo "⚠ content présent: $CONTENT"
fi

# Vérifier qu'il n'y a PAS de XML dans content
if [ "$HAS_XML" -eq 0 ]; then
    echo "✓ Pas de XML détecté (réponse déjà bien formée)"
else
    echo "✗ XML détecté dans content (réponse mal formée)"
    SUCCESS=false
fi

echo ""
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
if [ "$SUCCESS" = true ]; then
    echo "  ✅ TEST RÉUSSI"
    echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
    echo ""
    echo "Le proxy a correctement laissé passer la réponse bien formée !"
    echo ""
    echo "Détails du tool call:"
    echo "$RESPONSE" | jq '.choices[0].message.tool_calls[0]'
else
    echo "  ❌ TEST ÉCHOUÉ"
    echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
    echo ""
    echo "La réponse ne correspond pas au format attendu."
fi
