/*
 * albert-modeles.js
 * Ajoute au provider llm-proxy les modèles Albert annoncés par GET /v1/models,
 * qu'OpenCode ne sait pas découvrir seul sur un provider openai-compatible.
 *
 * A copier dans ~/.config/opencode/plugin/, relancer OpenCode ensuite.
 *
 * Auteur : O. Booklage
 * Date : Juillet 2026
 * Licence : CC BY-SA 4.0
 */

/* Nom du provider à compléter, tel qu'il figure dans opencode.json. */
const PROVIDER = "llm-proxy";

/* Un proxy arrêté ne doit pas retarder le démarrage d'OpenCode. */
const DELAI_MAX_MS = 2000;

/* Albert n'annonce pas la limite de sortie. Valeur reprise de la configuration
   OpenCode publiée par l'équipe Albert. */
const SORTIE_MAX = 32768;

/* Repli quand Albert ne déclare pas de fenêtre. Bas exprès : sous-estimer vaut
   mieux que dépasser. */
const FENETRE_PAR_DEFAUT = 32768;

/* Tableau vide en cas d'échec : le plugin ne doit jamais bloquer le démarrage.
   Le jeton est celui du provider : sans lui, un proxy protégé répond 401. */
async function lireModelesDuProxy(baseUrl, jeton) {
  const url = `${baseUrl.replace(/\/$/, "")}/models`;
  const signal = AbortSignal.timeout(DELAI_MAX_MS);
  const entetes = jeton ? { Authorization: `Bearer ${jeton}` } : {};

  try {
    const reponse = await fetch(url, { signal, headers: entetes });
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

/* Types de modèles Albert utilisables en conversation. Les autres, la
   transcription audio par exemple, n'ont rien à faire dans le sélecteur. */
const TYPES_CONVERSATION = ["text-generation", "image-text-to-text"];

/* Vrai si l'entrée peut converser. Une entrée sans model_type est gardée : le
   proxy omet le champ quand il sert son dernier état connu. */
function saitConverser(entree) {
  if (!entree.model_type) {
    return true;
  }
  return TYPES_CONVERSATION.includes(entree.model_type);
}

/* Une entrée de /v1/models vers le couple [alias, modèle OpenCode]. */
function versModeleOpenCode(entree) {
  const identifiant = entree.id ?? "";
  /*
  L'id porte le préfixe destiné à Claude Code, les clients OpenAI veulent
  l'alias court. C'est celui des aliases qui termine l'id.
  */
  const court = entree.aliases?.find(function (candidat) {
    return identifiant.endsWith(candidat);
  });
  const alias = court ?? identifiant;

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
        /* Nommer les providers déclarés : le plus souvent celui du proxy
           porte un autre nom et il suffit de corriger PROVIDER. */
        const declares = Object.keys(config.provider || {}).join(", ") || "aucun";
        console.error(
          `[albert-modeles] provider "${PROVIDER}" absent de la configuration (déclarés : ${declares}), découverte ignorée.`,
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

      /* OpenCode a déjà substitué {file:...} ou {env:...} ici. */
      const entrees = await lireModelesDuProxy(baseUrl, provider.options?.apiKey);
      if (entrees.length === 0) {
        return;
      }

      /*
      Fusion champ par champ, pas modèle par modèle : une entrée écrite à la
      main peut n'ajouter que `reasoning: true` sans perdre le reste.
      */
      const decouverts = Object.fromEntries(
        entrees.filter(saitConverser).map(versModeleOpenCode),
      );
      const declares = provider.models ?? {};
      const fusionnes = {};

      for (const [alias, decouvert] of Object.entries(decouverts)) {
        fusionnes[alias] = { ...decouvert, ...(declares[alias] ?? {}) };
      }
      /* Un modèle déclaré mais absent de la découverte est gardé tel quel. */
      for (const [alias, declare] of Object.entries(declares)) {
        if (!fusionnes[alias]) {
          fusionnes[alias] = declare;
        }
      }

      provider.models = fusionnes;
    },
  };
};
