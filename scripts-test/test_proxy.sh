#!/usr/bin/env bash
#
# test_proxy.sh -- vérifie que le proxy redresse une réponse malformée d'Albert.
# Envoie une requête au proxy local et contrôle la sortie.
#
# Auteur : O. Booklage
# Date : Septembre 2026
# Licence : MIT
#
set -euo pipefail

# Couleurs pour l'output
GREEN='\033[0;32m'
BLUE='\033[0;34m'
RED='\033[0;31m'
NC='\033[0m' # No Color

echo -e "${BLUE}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
echo -e "${BLUE}  Test du Proxy LLM - Correction des Tool Calls${NC}"
echo -e "${BLUE}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
echo ""

# Configuration
PROXY_URL="http://localhost:8080/v1/chat/completions"

echo -e "${GREEN}➤${NC} URL du proxy: ${PROXY_URL}"
echo ""

# Requête de test avec tool calling
echo -e "${GREEN}➤${NC} Envoi de la requête avec tool calling..."
echo ""

RESPONSE=$(curl -s -X POST "${PROXY_URL}" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "openweight-code",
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

echo -e "${GREEN}➤${NC} Réponse reçue:"
echo ""
echo "${RESPONSE}" | jq '.'
echo ""

# Vérifications
echo -e "${BLUE}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
echo -e "${BLUE}  Vérifications${NC}"
echo -e "${BLUE}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
echo ""

TOOL_CALLS_COUNT=$(echo "${RESPONSE}" | jq '.choices[0].message.tool_calls | length')
FINISH_REASON=$(echo "${RESPONSE}" | jq -r '.choices[0].finish_reason')
CONTENT=$(echo "${RESPONSE}" | jq -r '.choices[0].message.content')

echo -e "${GREEN}✓${NC} Nombre de tool_calls: ${TOOL_CALLS_COUNT}"
echo -e "${GREEN}✓${NC} finish_reason: ${FINISH_REASON}"
echo -e "${GREEN}✓${NC} content: ${CONTENT}"
echo ""

# Test des résultats attendus
if [ "${TOOL_CALLS_COUNT}" -gt 0 ] && [ "${FINISH_REASON}" = "tool_calls" ]; then
    echo -e "${GREEN}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
    echo -e "${GREEN}  ✅ TEST RÉUSSI${NC}"
    echo -e "${GREEN}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
    echo ""
    echo -e "Le proxy a correctement transformé la réponse XML en JSON !"
    echo ""
    
    # Afficher les détails du tool call
    echo -e "${BLUE}Détails du tool call:${NC}"
    echo "${RESPONSE}" | jq '.choices[0].message.tool_calls[0]'
    
    exit 0
else
    echo -e "${RED}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
    echo -e "${RED}  ❌ TEST ÉCHOUÉ${NC}"
    echo -e "${RED}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
    echo ""
    echo -e "${RED}La réponse n'a pas été correctement transformée.${NC}"
    echo ""
    exit 1
fi
