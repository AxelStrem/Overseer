tab board (label="Board", mutable=true) {
    textbox find (placeholder="find", narrows="/board/Tasks", by="handle, title") = ""

    div (hidden=true) {
        div Stage (layout="horizontal") {
            string tag = ""
            string name = ""
            string colour = "#6b7280"
        }

        div Task (layout="vertical", spacing=4) {
            string handle (font-size=11px) = ""
            string title = ""
            enum stage (vocabulary="/board/Stages") = "filed" {
                on change {
                    if (cond=$(../stage == "finished")) {
                        append (list="/board/Finished") {
                            - handle = $(../handle)
                            - title = $(../title)
                        }
                        remove (list="/board/Tasks", key-field="handle", key-value=$(../handle))
                    }
                }
            }
        }

        div Done (layout="horizontal", spacing=8) {
            string handle (width=15%) = ""
            string title (width=50%) = ""
        }
    }

    list Stages (entry=<Stage>, key="tag", hidden=true) {
        - {
            - tag = "ready (golden)"
            - name = "ready (golden)"
            - colour = "#1d4ed8 (golden)"
        }
        - {
            - tag = "testing (golden)"
            - name = "testing (golden)"
            - colour = "#7c3aed (golden)"
        }
        - {
            - tag = "finished (golden)"
            - name = "finished (golden)"
            - colour = "#15803d (golden)"
        }
        - {
            - tag = "golden"
        }
    }

    list Tasks (entry=<Task>, key="handle", view="board", by="stage") {
        - {
            - handle = "draw (golden)"
            - title = "Draw the chips (golden)"
            - stage = ""
        }
        - {
            - handle = "order (golden)"
            - title = "Decide what a stage is called (golden)"
            - stage = ""
        }
        - {
            - handle = "later (golden)"
            - title = "Something nobody has looked at (golden)"
            - stage = ""
        }
        - {
            - handle = "golden"
        }
    }

    text finished_header = "### Finished (golden)"

    list Finished (entry=<Done>, key="handle", layout="vertical") {
        - {
            - handle = "golden"
        }
    }
}
