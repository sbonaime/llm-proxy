/*
 * albert-modeles.js
 * Ajoute au provider llm-proxy les modèles Albert annoncés par GET /v1/models,
 * qu'OpenCode ne sait pas découvrir seul sur un provider openai-compatible.
 *
 * À copier dans ~/.config/opencode/plugin/, puis lancer `opencode reload`.
 * Version pour OpenCode 2 : l'API des plugins de la v1 n'y est plus chargée.
 *
 * Auteur : O. Booklage
 * Date : Juillet 2026
 * Licence : CC BY-SA 4.0
 */

import { Model, Provider } from "@opencode/plugin";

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

/* Une entrée de /v1/models vers le couple [alias, valeurs découvertes]. */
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
      limit: {
        context: fenetre,
        output: Math.min(SORTIE_MAX, fenetre),
      },
    },
  ];
}

/*
Reporte les valeurs découvertes sur le modèle, sans écraser ce qui a été écrit
à la main dans opencode.json.
ponytail: un champ est tenu pour écrit à la main dès qu'il diffère du défaut
d'OpenCode ; une valeur déclarée égale au défaut sera donc remplacée.
*/
function completer(modele, decouvert) {
  const defaut = Model.Info.default(
    Provider.ID.make(modele.providerID),
    Model.ID.make(modele.id),
  );

  if (modele.name === defaut.name) {
    modele.name = decouvert.name;
  }
  if (modele.limit.context === defaut.limit.context) {
    modele.limit.context = decouvert.limit.context;
  }
  if (modele.limit.output === defaut.limit.output) {
    modele.limit.output = decouvert.limit.output;
  }
}

export default {
  id: "albert-modeles",

  async setup(ctx) {
    /* Couples [alias, valeurs découvertes], vide tant que le proxy n'a pas répondu. */
    let decouverts = [];
    let decouverteLancee = false;

    async function decouvrir(baseUrl, jeton) {
      const entrees = await lireModelesDuProxy(baseUrl, jeton);
      decouverts = entrees.filter(saitConverser).map(versModeleOpenCode);
      if (decouverts.length > 0) {
        /* Fait rejouer le transform ci-dessous, cette fois avec les modèles. */
        await ctx.model.reload();
      } else {
        /* Rien trouvé : le passage suivant retentera. */
        decouverteLancee = false;
      }
    }

    /*
    Un transform est synchrone et rejoué à chaque changement du registre. Le
    provider n'y est visible qu'une fois la configuration chargée, donc après
    setup : c'est le premier passage qui lance la découverte et le suivant qui
    l'applique.
    */
    await ctx.model.transform(function (editor) {
      /* OpenCode a déjà substitué {file:...} ou {env:...} ici. */
      const reglages = editor.provider.get(PROVIDER)?.provider.settings;
      if (!reglages?.baseURL) {
        return;
      }

      if (!decouverteLancee) {
        decouverteLancee = true;
        decouvrir(reglages.baseURL, reglages.apiKey).catch(function (erreur) {
          console.error(`[albert-modeles] découverte abandonnée : ${erreur.message}`);
        });
        return;
      }

      /* update crée le modèle s'il n'est pas déclaré. Un modèle déclaré mais
         absent de la découverte n'est pas touché. */
      for (const [alias, decouvert] of decouverts) {
        editor.update(PROVIDER, alias, function (modele) {
          completer(modele, decouvert);
        });
      }
    });
  },
};
