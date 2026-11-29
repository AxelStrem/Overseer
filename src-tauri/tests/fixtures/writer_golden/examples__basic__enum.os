// One value out of a list of them.
//
// An `enum` reads the same vocabulary a `tags` field does and draws the same chip, holding one.
// Pressing it offers the other values in the order the list gives them. A field can say what
// happens when it changes: here, choosing "finished" moves the task to Finished, which is what a
// finish button would otherwise be for.
tab stages (label="Stages", mutable=true) {
    text intro = "## A plan, by stage (golden)"

    div (hidden=true) {
        div Stage (layout="horizontal") {
            string tag = ""
            string name = ""
            string colour = "#6b7280"
        }

        div Task (layout="horizontal", spacing=8, alignment="center") {
            string handle (width=15%) = ""
            string title (width=50%) = ""
            enum stage (vocabulary="/stages/Stages", width=20%) = "filed" {
                on change {
                    if (cond=$(../stage == "finished")) {
                        append (list="/stages/Finished") {
                            - handle = $(../handle)
                            - title = $(../title)
                        }
                        remove (list="/stages/Tasks", key-field="handle", key-value=$(../handle))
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
            - tag = "asked (golden)"
            - name = "asked (golden)"
            - colour = "#b45309 (golden)"
        }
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

    // A formula reads the stage as the text it is.
    int ready (label="ready to start") = $(Tasks.filter(|x| x/stage == "ready").count())

    list Tasks (entry=<Task>, key="handle", layout="vertical") {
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
