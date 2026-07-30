/*
 * albert-modeles.js
 * Découverte automatique des modèles Albert exposés par le proxy llm-proxy.
 *
 * OpenCode ne découvre pas les modèles d'un provider "openai-compatible" : il
 * n'affiche dans /model que ceux déclarés à la main dans opencode.json. Chaque
 * nouveau modèle Albert (openweight-code-2, openweight-ocr...) devait donc être
 * ajouté au fichier pour devenir visible.
 *
 * Ce plugin interroge GET /v1/models du proxy au démarrage et complète la
 * configuration avec ce qu'Albert annonce, fenêtre de contexte comprise : le
 * proxy relaie le champ max_context_length d'Albert sur cet endpoint. Un proxy
 * qui ne le relaierait pas encore fait retomber sur FENETRE_PAR_DEFAUT.
 *
 * Installation : ce fichier suffit, OpenCode charge les plugins de
 * ~/.config/opencode/plugin/ au démarrage. Il faut relancer OpenCode après
 * l'avoir modifié.
 *
 * Auteur : O. Booklage
 * Date : Juillet 2026
 * Licence : CC BY-SA 4.0
 */

/* Nom du provider à compléter, tel qu'il figure dans opencode.json. */
const PROVIDER = "ProxyLLM";

/* Délai maximal accordé au proxy. Un proxy arrêté ne doit pas retarder le
   démarrage d'OpenCode : au-delà, on garde les modèles déjà déclarés. */
const DELAI_MAX_MS = 2000;

/* Plafond de jetons de sortie déclaré à OpenCode. Albert n'annonce pas cette
   limite, seulement la fenêtre d'entrée ; cette valeur est celle de la
   configuration OpenCode publiée par l'équipe Albert. */
const SORTIE_MAX = 32768;

/* Fenêtre repliée quand Albert n'en déclare aucune pour un modèle. Volontairement
   basse : mieux vaut sous-estimer que laisser OpenCode dépasser la fenêtre réelle. */
const FENETRE_PAR_DEFAUT = 32768;

/* Préfixe que le proxy ajoute aux identifiants pour Claude Code, qui ignore les
   modèles dont l'id ne commence pas par "claude" ou "anthropic". Les clients
   OpenAI, eux, doivent envoyer l'alias court. */
const PREFIXE_PROXY = "anthropic-albert/";

/*
Interroge le proxy et renvoie la liste des modèles annoncés.
Renvoie un tableau vide en cas d'échec : le plugin ne doit jamais empêcher
OpenCode de démarrer.
*/
async function lireModelesDuProxy(baseUrl) {
  const url = `${baseUrl.replace(/\/$/, "")}/models`;
  const signal = AbortSignal.timeout(DELAI_MAX_MS);

  try {
    const reponse = await fetch(url, { signal });
    if (!reponse.ok) {
      console.error(`[albert-modeles] ${url} a répondu ${reponse.status}`);
      return [];
    }
    const corps = await reponse.json();
    return Array.isArray(corps.data) ? corps.data : [];
  } catch (erreur) {
    console.error(`[albert-modeles] ${url} injoignable : ${erreur.message}`);
    return [];
  }
}

/*
Transforme une entrée de /v1/models en couple [alias, description OpenCode].
L'alias est l'identifiant à envoyer à Albert, donc sans le préfixe du proxy.
*/
function versModeleOpenCode(entree) {
  const identifiant = entree.id ?? "";
  const alias = identifiant.startsWith(PREFIXE_PROXY)
    ? identifiant.slice(PREFIXE_PROXY.length)
    : identifiant;

  const fenetre = entree.max_context_length ?? FENETRE_PAR_DEFAUT;

  return [
    alias,
    {
      name: entree.display_name ?? alias,
      tool_call: true,
      limit: {
        context: fenetre,
        output: Math.min(SORTIE_MAX, fenetre),
      },
    },
  ];
}

export const AlbertModeles = async () => {
  return {
    async config(config) {
      const provider = config.provider?.[PROVIDER];
      if (!provider) {
        console.error(
          `[albert-modeles] provider "${PROVIDER}" absent de la configuration, découverte ignorée.`,
        );
        return;
      }

      const baseUrl = provider.options?.baseURL;
      if (!baseUrl) {
        console.error(
          `[albert-modeles] provider "${PROVIDER}" sans baseURL, découverte ignorée.`,
        );
        return;
      }

      const entrees = await lireModelesDuProxy(baseUrl);
      if (entrees.length === 0) {
        return;
      }

      // Fusion champ par champ, et non modèle par modèle : une entrée écrite à la
      // main peut ainsi n'ajouter qu'un réglage, `reasoning: true` par exemple,
      // sans perdre le nom ni la fenêtre que la découverte apporte. Ce qui est
      // écrit à la main l'emporte toujours, champ par champ.
      const decouverts = Object.fromEntries(entrees.map(versModeleOpenCode));
      const declares = provider.models ?? {};
      const fusionnes = {};

      for (const [alias, decouvert] of Object.entries(decouverts)) {
        fusionnes[alias] = { ...decouvert, ...(declares[alias] ?? {}) };
      }
      // Un modèle déclaré mais absent de la découverte est conservé tel quel :
      // il peut viser un routeur que le proxy n'expose pas.
      for (const [alias, declare] of Object.entries(declares)) {
        if (!fusionnes[alias]) {
          fusionnes[alias] = declare;
        }
      }

      provider.models = fusionnes;
    },
  };
};
