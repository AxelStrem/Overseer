tab canvas (label="Canvas", mutable=true) {
    textbox find (placeholder="find", narrows="/canvas/Notes", by="title") = ""

    div (hidden=true) {
        div Card (layout="vertical", padding=6, border-radius=8px, spacing=4) {
            string title (label="") = ""
            text body (label="") = ""
            float x (hidden=true) = 0
            float y (hidden=true) = 0
        }

        div Zone (layout="vertical", padding=6, border-radius=10px, background-color="#2563eb14") {
            string title (label="", font-weight="bold") = ""
            float x (hidden=true) = 0
            float y (hidden=true) = 0
            float w (hidden=true) = 300
            float h (hidden=true) = 200
        }
    }

    list Notes (entry=<Card>, view="canvas", x="x", y="y", under="/canvas/Zones") {
        - {
            - title = "Resolver (golden)"
            - body = "Works out its values. (golden)"
            - x = 520.5
            - y = 50.5
        }
        - {
            - title = "Writer (golden)"
            - body = "Gives back the bytes it was given. (golden)"
            - x = 400.5
            - y = 300.5
        }
        - {
            - title = "Not placed yet (golden)"
            - body = " (golden)"
            - x = 0.5
            - y = 0.5
        }
        - { }
    }

    list Zones (entry=<Zone>, key="title", view="canvas", x="x", y="y", w="w", h="h") {
        - {
            - title = "Writing (golden)"
            - x = 380.5
            - y = 250.5
            - w = 300.5
            - h = 220.5
        }
        - {
            - title = "golden"
        }
    }

    button add (label="Add a note") {
        on click {
            append (list="../Notes") {
                - title = "Untitled"
            }
        }
    }
}
