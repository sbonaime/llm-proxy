# ======================================================================
# claude-albert.ps1 - Lanceur Claude Code vers le proxy llm-proxy (Windows)
#
# Équivalent Windows de claude-albert.sh. Aucun paramètre : le script pose les
# variables d'environnement voulues et lance Claude Code. Le proxy doit déjà
# tourner sur 127.0.0.1:8080 ou à l'adresse donnée par LLM_PROXY_URL. La
# découverte des modèles Albert est active : on choisit le modèle avec la
# commande /model dans Claude Code. Les variables ne valent que pour ce
# processus et ses enfants : la configuration globale de Claude Code n'est pas
# touchée.
#
# Encodage : UTF-8 avec BOM, obligatoire pour PowerShell 5.1 (sans BOM, il
# interprète un .ps1 en Windows-1252 et corrompt les caractères accentués) ;
# pwsh/PowerShell 7+ lit correctement les deux formes.
#
# Auteur : O. Booklage
# Date : Juillet 2026
# Licence : Licence Ouverte 2.0 (Etalab)
# ======================================================================

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$UrlProxy = if ($env:LLM_PROXY_URL) { $env:LLM_PROXY_URL } else { 'http://127.0.0.1:8080' }

# Modèle de démarrage écrit en dur : Claude Code lit la fenêtre de contexte au
# lancement et /v1/models ne désigne aucun modèle par défaut. Son ordre suit
# Albert, qui met parfois un modèle d'embeddings en tête (#104).
$Modele = 'openweight-large'
$Fenetre = 0
$entetes = @{}
if ($env:PROXY_API_KEY) { $entetes['x-api-key'] = $env:PROXY_API_KEY }
try {
    $reponse = Invoke-RestMethod -Uri "$UrlProxy/v1/models" -Headers $entetes -TimeoutSec 5
    $entree = @($reponse.data) | Where-Object { $_.display_name -eq $Modele } | Select-Object -First 1
    if ($entree) {
        # Absente quand Albert ne déclare pas la fenêtre.
        if ($entree.PSObject.Properties['max_context_length']) {
            $Fenetre = [int]$entree.max_context_length
        }
    } else {
        # Modèle retiré : Claude Code garde son modèle par défaut.
        $Modele = ''
    }
} catch {
    # Proxy injoignable : Claude Code garde son modèle par défaut, redirigé
    # par le repli du proxy.
    $Modele = ''
}

# La découverte des modèles Albert (/model) est toujours active. Le modèle actif
# est passé sous forme aliasée (anthropic-albert/<modele>, préfixe correspondant
# à ALIAS_MODELE_ALBERT côté proxy) pour coïncider avec une entrée de /v1/models.
$env:ANTHROPIC_BASE_URL         = $UrlProxy
# Le jeton du proxy s'il est posé, sinon une valeur factice.
if ($env:PROXY_API_KEY) {
  $env:ANTHROPIC_AUTH_TOKEN     = $env:PROXY_API_KEY
} else {
  $env:ANTHROPIC_AUTH_TOKEN     = 'albert-proxy'
}
$env:ANTHROPIC_SMALL_FAST_MODEL = 'openweight-small'
$env:CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY = '1'
# Moins d'appels vers Anthropic (voir docs/clients/claude-code.md).
$env:CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC = '1'

if (-not [string]::IsNullOrWhiteSpace($Modele)) {
    $env:ANTHROPIC_MODEL = "anthropic-albert/$Modele"
}

# Sans fenêtre, Claude Code suppose 200 000 jetons. Compactage à 90 %, comme
# dans claude-albert.sh.
if ($Fenetre -gt 0) {
    $env:CLAUDE_CODE_MAX_CONTEXT_TOKENS  = "$Fenetre"
    $env:CLAUDE_CODE_AUTO_COMPACT_WINDOW = "$([math]::Floor($Fenetre * 9 / 10))"
}

$affiche = if ([string]::IsNullOrWhiteSpace($Modele)) { 'par défaut' } else { $Modele }
Write-Host "Lancement de Claude Code (modèle $affiche) ..."

# WebSearch n'est pas exécuté par le client mais par l'infrastructure d'Anthropic
# et Albert n'a rien d'équivalent : le proxy écarte l'outil de la requête. Exposé
# quand même, il ne renvoie jamais rien, ce que le modèle prend pour une
# recherche infructueuse et relance en boucle. Mieux vaut ne pas le proposer : la
# recherche passe par un serveur MCP de navigateur. À retirer si le passthrough
# Anthropic est activé, les modèles Claude sachant s'en servir.
# Mode manual : derrière le proxy, le mode auto ne peut pas vérifier les commandes.
& claude --permission-mode manual --disallowedTools WebSearch
