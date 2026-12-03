tab bucket (label="Bucket list", mutable=true) {
    context theme {
        - backdrop {
            - stars {
                - kind = "icon"
                - source = "star, sparkles"
                - color = $(accent)
                - opacity = 0.25
                - size = "2%"
                - count = 18
                - motion = "sparkle"
                - period = "9s"
            }
            - glow {
                - kind = "gradient"
                - from = $(accent + "33")
                - to = "transparent"
                - angle = 135
                - center = "30%"
                - motion = "turn"
                - period = "90s"
            }
            - dawn {
                - kind = "gradient"
                - from = $(warning + "1a")
                - to = "transparent"
                - angle = 315
                - center = "25%"
                - motion = "drift"
                - period = "40s"
            }
            - base {
                - kind = "gradient"
                - from = $(background)
                - to = $(surface)
                - angle = 160
            }
        }
        - button {
            - hover = "lift"
        }
    }
    context tint = $(theme/accent)
    context stamp = "sparkles"

    div (hidden=true) {
        div Label (layout="vertical", width=320px, margin=0, spacing=0, padding=4, border-radius=12px,
                   background-color=$(color + "26")) {
            div (layout="horizontal", margin=0, spacing=4, alignment="center") {
                string name (label="", font-weight="bold", font-size=13px, padding=0, width=38%) = ""
                string tag (label="", font-size=11px, font-color="#9ca3af", padding=0, width=24%) = ""
                string color (label="", view="color", font-size=11px, font-color="#9ca3af", padding=0, width=28%) = "#6b7280"
                button about (icon="note", margin=0, padding=0, width=10%, hover-text="What this tag is about",
                              background-color="transparent", hover-color=#8882,
                              font-color=$(../About/about == "" ? theme/muted : theme/text)) {
                    on click {
                        toggle_fold (path="../About")
                    }
                }
            }
            div About (foldable=true, folded=true, margin=0) {
                text about (label="", font-size=12px, padding=4) = ""
            }
        }

        div Thing (layout="vertical", spacing=0, padding=12, margin=4, border-radius=14px,
                   background-color=$(theme/surface + "cc"), shadow="lifted") {
            context theme {
                - backdrop (base=none) {
                    - mark {
                        - kind = "icon"
                        - source = $(stamp)
                        - color = $(tint)
                        - opacity = 0.06
                        - size = "90%"
                        - position = "right -8% center"
                    }
                    - corner {
                        - kind = "gradient"
                        - from = $(tint)
                        - to = "transparent"
                        - angle = 225
                        - sharpness = "100%"
                        - size = "22px"
                        - position = "right top"
                    }
                    - sheen {
                        - kind = "gradient"
                        - from = $(tint + "22")
                        - to = "transparent"
                        - angle = 160
                        - center = "35%"
                    }
                }
            }
            timestamp added (hidden=true) = "2026-01-01T00:00:00Z"

            div (layout="horizontal", margin=0, spacing=2, alignment="center") {
                text name (label="", font-weight="bold", font-size=16px, width=70%, padding=0) = ""
                button describe (icon="note", margin=0, padding=4, hover-text="Describe it",
                                 background-color="transparent", hover-color=#8882, font-color=$(theme/muted),
                                 hidden=$(../description != "")) {
                    on click {
                        start_editing (path="../description")
                    }
                }
                button drop (icon="trash-2", margin=0, padding=4, hover-text="Remove it",
                             background-color="transparent", hover-color=#8882, font-color=$(theme/muted)) {
                    on click {
                        if (cond=$(/bucket/All.filter(|x| x/added == ../added).count() > 0)) {
                            remove (list="/bucket/All", key-field="added", key-value=$(../added))
                        }
                        if (cond=$(/bucket/Planned.filter(|x| x/added == ../added).count() > 0)) {
                            remove (list="/bucket/Planned", key-field="added", key-value=$(../added))
                        }
                        if (cond=$(/bucket/Done.filter(|x| x/added == ../added).count() > 0)) {
                            remove (list="/bucket/Done", key-field="added", key-value=$(../added))
                        }
                    }
                }
            }
            text description (label="", font-size=13px, font-color=$(theme/muted), margin=0,
                              hidden=$(description == "")) = ""
            div (layout="horizontal", margin=0, spacing=6, alignment="center") {
                int priority (label="", hover-text="Priority", font-size=12px, font-weight="bold",
                              font-color=$(tint), width=40px) = 0
                tags labels (label="", vocabulary="/bucket/Labels", font-size=12px, margin=0) = ""
            }
        }

        <Thing> PlannedThing {
            context tint = $(theme/warning)
            context stamp = "map-pin"
        }
        <Thing> DoneThing {
            context tint = $(theme/success)
            context stamp = "circle-check"
        }

        div Column (layout="vertical", min-width=300px, spacing=4, padding=12, border-radius=18px,
                    background-color=$(theme/surface + "66"), shadow="soft") { }
    }

    div (layout="vertical", spacing=12, padding=0) {
        div NewThing (layout="horizontal", spacing=8, alignment="center", padding=12, border-radius=18px,
                      background-color=$(theme/surface + "99"), shadow="soft") {
            textbox name (label="", placeholder="what", width=25%) = ""
            textbox description (label="", placeholder="why, where, who recommended it", width=45%) = ""
            textbox labels (label="", placeholder="tags", vocabulary="/bucket/Labels", width=20%) = ""
            button add (icon="plus", label="Add", margin=0) {
                on click {
                    if (cond=$(../name == "")) {
                        refuse = "say what it is"
                    }
                    prepend (list="/bucket/All", from="..") {
                        - added = $(now())
                    }
                }
            }
        }
        div (layout="flow", min-width=300px, spacing=12, padding=0) {
            <Column> {
                text all_header (font-weight="bold", font-size=20px, margin=0, padding=0,
                                 mutable=false) = $("All · " + /bucket/All.count())
                list All (entry=<Thing>, key="added", movable=true, layout="vertical", spacing=6, border-style=none, padding=0) {
                    - {
                        - added = "golden"
                    }
                }
            }
            <Column> {
                text planned_header (font-weight="bold", font-size=20px, margin=0, padding=0,
                                     mutable=false) = $("Planned · " + /bucket/Planned.count())
                list Planned (entry=<PlannedThing>, key="added", movable=true, layout="vertical", spacing=6, border-style=none, padding=0) {
                    - {
                        - added = "golden"
                    }
                }
            }
            <Column> {
                text done_header (font-weight="bold", font-size=20px, margin=0, padding=0,
                                  mutable=false) = $("Done · " + /bucket/Done.count())
                list Done (entry=<DoneThing>, key="added", movable=true, layout="vertical", spacing=6, border-style=none, padding=0) {
                    - {
                        - added = "golden"
                    }
                }
            }
        }
        <Column> {
            text tags_header (font-weight="bold", font-size=20px, margin=0, padding=0) = "Tags (golden)"
            list Labels (entry=<Label>, key="tag", layout="flow", min-width=260px, spacing=6,
                         border-style=none, padding=0) {
                - {
                    - tag = "golden"
                }
            }
            div NewTag (layout="horizontal", margin=0, spacing=6, alignment="center", border-style=none, padding=0) {
                textbox tag (label="", placeholder="tag", width=120px) = ""
                textbox name (label="", placeholder="shown as", width=200px) = ""
                textbox color (label="", view="color", width=56px) = "#6b7280"
                button add (icon="plus", label="tag", margin=0) {
                    on click {
                        if (cond=$(../tag == "")) {
                            refuse = "say a tag"
                        }
                        if (cond=$(/bucket/Labels.filter(|x| x/tag == ../tag).count() > 0)) {
                            refuse = "this tag is there already"
                        }
                        append (list="/bucket/Labels", from="..")
                    }
                }
            }
        }
    }
}
