//! Format DSML de DeepSeek, rendu en texte quand vLLM ne le reconnaît pas.

use super::super::*;
use super::create_malformed_response;

/// Ticket 95, mot pour mot : le bloc s'ouvre sur une balise fermante.
const APPEL_DU_TICKET_95: &str = "Je regarde la fonction.\n\n\
    </｜DSML｜tool_calls>\n\
    <｜DSML｜invoke name=\"bash\">\n\
    <｜DSML｜parameter name=\"command\" string=\"true\">cd ~/Dev/mcp-docs && sed -n '32,46p' src/mcp_docs/tools.py</｜DSML｜parameter>\n\
    </｜DSML｜invoke>\n\
    </｜DSML｜tool_calls>";

#[test]
fn l_appel_dsml_du_ticket_95_est_converti() {
    let outils = ["bash".to_string()];
    let interception = ToolCallFixerInterceptor::new()
        .intercept_avec_outils(create_malformed_response(APPEL_DU_TICKET_95), &outils)
        .unwrap();

    let choix = &interception.reponse.choices[0];
    assert!(choix.message.content.is_none());
    assert_eq!(choix.finish_reason.as_deref(), Some("tool_calls"));
    assert_eq!(interception.corrections, vec!["tool_calls_dsml"]);

    let appels = choix.message.tool_calls.as_ref().unwrap();
    assert_eq!(appels.len(), 1);
    assert_eq!(appels[0].function.name, "bash");
    let args: serde_json::Value = serde_json::from_str(&appels[0].function.arguments).unwrap();
    assert_eq!(
        args["command"],
        "cd ~/Dev/mcp-docs && sed -n '32,46p' src/mcp_docs/tools.py"
    );
}

/// `string="true"` garde la valeur en chaîne même si elle ressemble à du
/// JSON ; sinon la valeur est lue comme du JSON.
#[test]
fn l_attribut_string_decide_du_type_de_la_valeur() {
    let contenu = "<｜DSML｜tool_calls>\n\
        <｜DSML｜invoke name=\"lire\">\n\
        <｜DSML｜parameter name=\"ligne\" string=\"true\">42</｜DSML｜parameter>\n\
        <｜DSML｜parameter name=\"nombre\" string=\"false\">5</｜DSML｜parameter>\n\
        </｜DSML｜invoke>\n\
        </｜DSML｜tool_calls>";

    let reponse = ToolCallFixerInterceptor::new()
        .intercept(create_malformed_response(contenu))
        .unwrap()
        .reponse;

    let appels = reponse.choices[0].message.tool_calls.as_ref().unwrap();
    let args: serde_json::Value = serde_json::from_str(&appels[0].function.arguments).unwrap();
    assert_eq!(args["ligne"], "42");
    assert_eq!(args["nombre"], 5);
}

#[test]
fn plusieurs_appels_dsml_sont_tous_convertis() {
    let contenu = "<｜DSML｜invoke name=\"lire\">\n\
        <｜DSML｜parameter name=\"chemin\" string=\"true\">a.txt</｜DSML｜parameter>\n\
        </｜DSML｜invoke>\n\
        <｜DSML｜invoke name=\"ecrire\">\n\
        <｜DSML｜parameter name=\"chemin\" string=\"true\">b.txt</｜DSML｜parameter>\n\
        </｜DSML｜invoke>";

    let reponse = ToolCallFixerInterceptor::new()
        .intercept(create_malformed_response(contenu))
        .unwrap()
        .reponse;

    let appels = reponse.choices[0].message.tool_calls.as_ref().unwrap();
    let noms: Vec<&str> = appels.iter().map(|a| a.function.name.as_str()).collect();
    assert_eq!(noms, ["lire", "ecrire"]);
}
