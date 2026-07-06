# ======================================================================
# claude-albert.ps1 - Lanceur Claude Code vers le proxy llm-proxy (Windows)
#
# Equivalent Windows de claude-albert.sh. Aucun parametre : le script pose les
# variables d'environnement voulues et lance Claude Code. Le proxy doit deja
# tourner sur 127.0.0.1:8080. La decouverte des modeles Albert est active : on
# choisit le modele avec la commande /model dans Claude Code. Les variables ne
# valent que pour ce processus et ses enfants : la configuration globale de
# Claude Code n'est pas touchee.
#
# Encodage : ASCII pur. PowerShell 5.1 interprete un .ps1 sans BOM en
# Windows-1252 ; on evite donc tout caractere accentue dans ce fichier.
#
# Auteur : O. Booklage
# Date : Juillet 2026
# Licence : Licence Ouverte 2.0 (Etalab)
# ======================================================================

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$UrlProxy = 'http://127.0.0.1:8080'

# Premier modele propose par le proxy (premiere entree de /v1/models, champ
# display_name). Sert de modele actif au demarrage ; on en change ensuite avec
# la commande /model dans Claude Code.
$Modele = ''
try {
    $reponse = Invoke-RestMethod -Uri "$UrlProxy/v1/models" -TimeoutSec 5
    $liste = @($reponse.data)
    if ($liste.Count -gt 0) {
        $Modele = [string]$liste[0].display_name
    }
} catch {
    # Proxy injoignable : on laisse $Modele vide, Claude Code utilisera son
    # defaut, redirige par le repli du proxy.
}

# La decouverte des modeles Albert (/model) est toujours active. Le modele actif
# est passe sous forme aliasee (anthropic-albert/<modele>, prefixe correspondant
# a ALIAS_MODELE_ALBERT cote proxy) pour coincider avec une entree de /v1/models.
$env:ANTHROPIC_BASE_URL         = $UrlProxy
$env:ANTHROPIC_AUTH_TOKEN       = 'albert-proxy'
$env:ANTHROPIC_SMALL_FAST_MODEL = 'openweight-small'
$env:CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY = '1'

if (-not [string]::IsNullOrWhiteSpace($Modele)) {
    $env:ANTHROPIC_MODEL = "anthropic-albert/$Modele"
}

$affiche = if ([string]::IsNullOrWhiteSpace($Modele)) { 'par defaut' } else { $Modele }
Write-Host "Lancement de Claude Code (modele $affiche) ..."
& claude
