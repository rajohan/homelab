import source from "./home_assistant_card.py" with { type: "text" };

// Run the same allowlisted adapter inside the guest for discovery and installation.
export const homeAssistantCards = `
def ha_cards(driver, arguments, deadline):
    return json.loads(ha_guest_exec(driver, ["/usr/bin/docker", "exec", "homeassistant",
        "/usr/local/bin/python3", "-I", "-c", ${JSON.stringify(source)}, *arguments], deadline))
`;
