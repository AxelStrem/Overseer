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
            - title = "Parser"
            - body = "Reads a document."
            - x = 280
            - y = 50
        }
        - {
            - title = "Resolver"
            - body = "Works out its values."
            - x = 520
            - y = 50
        }
        - {
            - title = "Writer"
            - body = "Gives back the bytes it was given."
            - x = 400
            - y = 300
        }
        - {
            - title = "Not placed yet"
        }
    }

    list Zones (entry=<Zone>, key="title", view="canvas", x="x", y="y", w="w", h="h") {
        - {
            - title = "Reading"
            - x = 260
            - w = 500
            - h = 220
        }
        - {
            - title = "Writing"
            - x = 380
            - y = 250
            - h = 220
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
