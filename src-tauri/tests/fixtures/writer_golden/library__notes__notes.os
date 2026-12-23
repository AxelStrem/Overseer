// Notes: small thoughts, ideas and links kept for later, on shelves.
// -
// One list of live notes, drawn as a board with a lane for each shelf, and one list of archived
// ones. A note is its text, its kind, the shelf it sits on and its tags; dragging it to another
// lane moves it to that shelf, and the archive button moves it out of sight into Archive, from
// where it can be put back. Shelves, kinds and tags are lists of their own, on the last tab, so a
// new shelf - a new lane - is a row added there, not a change to the document.
// -
// Once a day one note older than a week is brought back to the top of the board, picked at random,
// so that something written and forgotten gets looked at again.

tab notes (label="Notes", mutable=true) {
    context theme {
        - accent = "#d97706"
        - mono = $(font)
        - radius = "14px"
        - field {
            - value-frame = "none"
        }
        - chip {
            - size = "12px"
            - padding = "2px 9px"
            - remove = "pointed"
        }
        - backdrop {
            - glow {
                - kind = "gradient"
                - from = $(accent + "22")
                - to = "transparent"
                - angle = 160
                - center = "18%"
            }
            - dots {
                - kind = "icon"
                - source = "lightbulb, sparkles, feather"
                - color = $(accent)
                - opacity = 0.18
                - size = "1.2%"
                - count = 18
                - motion = "sparkle"
                - period = "9s"
            }
        }
    }

    div (hidden=true) {
        // A kind, a shelf and a tag are each a handle, a name and a colour; a kind and a shelf have
        // an icon too, drawn on the note's card and in the lane's header.
        div Label (layout="horizontal", alignment="center", margin=0, padding=6, spacing=8, border-radius=10px,
                   background-color=$(color + "1f")) {
            string tag (label="", mutable=false, font-size=11px, font-color="#94a3b8", margin=0, padding=0, width=72px) = ""
            string name (label="", font-weight="600", margin=0, padding=0, width=1fr) = ""
            string icon (label="", placeholder="icon", font-size=12px, font-color="#94a3b8", margin=0, padding=0, width=96px) = ""
            string color (label="", view="color", font-size=11px, margin=0, padding=0, width=96px) = "#6b7280"
        }

        div Shelf (layout="horizontal", alignment="center", margin=0, padding=6, spacing=8, border-radius=10px,
                   background-color=$(color + "1f")) {
            string tag (label="", mutable=false, font-size=11px, font-color="#94a3b8", margin=0, padding=0, width=72px) = ""
            string name (label="", font-weight="600", margin=0, padding=0, width=1fr) = ""
            string color (label="", view="color", font-size=11px, margin=0, padding=0, width=96px) = "#6b7280"
            int holds (label="", mutable=false, suffix=" notes", font-size=12px, font-color="#94a3b8", margin=0, padding=0, width=72px) =
                $(/notes/Notes.filter(|x| x/shelf == ../tag).count())
            button drop (icon="trash-2", margin=0, hover-text="Remove this shelf",
                         background-color="transparent", hover-color=#8882) {
                on click {
                    if (cond=$(../holds > 0)) {
                        refuse = "move its notes to another shelf first"
                    }
                    remove (list="/notes/Shelves", key-field="tag", key-value=$(../tag))
                }
            }
        }

        // One template for a live note and an archived one: `archived` is empty while it is live,
        // so archiving and putting back are each one copy between the two lists, and a field added
        // here later goes both ways.
        div Note (layout="vertical", width=100%, margin=0, padding=12, spacing=6, border-radius=14px,
                  shadow=$(spotlit ? "floating" : "soft"),
                  border-style=$(spotlit ? "solid 2px " + kind_colour : "none")) {
            context theme {
                - backdrop {
                    - corner {
                        - kind = "gradient"
                        - from = $(kind_colour)
                        - to = "transparent"
                        - size = "22px"
                        - position = "right top"
                        - angle = 225
                        - sharpness = "100%"
                    }
                    - mark {
                        - kind = "icon"
                        - source = $(kind_icon)
                        - color = $(kind_colour)
                        - opacity = 0.08
                        - size = "64px"
                        - position = "right 6px bottom 6px"
                    }
                }
            }

            timestamp added (hidden=true) = "2026-01-01T00:00:00Z"
            string archived (hidden=true) = ""
            string kind_colour (hidden=true) = $(/notes/Kinds.filter(|k| k/tag == ../kind).map(|k| k/color).first("#94a3b8"))
            string kind_icon (hidden=true) = $(/notes/Kinds.filter(|k| k/tag == ../kind).map(|k| k/icon).first("sticky-note"))

            // Which note comes back today: the old ones are counted oldest first, and the one whose
            // place is today's pick is lit. Archived notes never come back.
            bool old (hidden=true) = $(../archived == "" && days_since(../added) >= 7)
            int place (hidden=true) = $(/notes/Notes.filter(|y| days_since(y/added) >= 7
                && millis_since_epoch(y/added) < millis_since_epoch(../added)).count())
            bool spotlit (hidden=true) = $(../old && ../place == /notes/Today/pick)

            div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=6, border-style=none) {
                enum kind (label="", vocabulary="/notes/Kinds", margin=0, padding=0) = "thought"
                string age (label="", mutable=false, font-size=11px, font-color="#94a3b8", margin=0, padding=0, width=1fr,
                            hover-text="When it was written") =
                    $(days_since(../added) <= 0 ? "today" : (days_since(../added) == 1 ? "yesterday" : days_since(../added) + " days ago"))
                button archive (icon="archive", margin=0, hover-text="Archive it: out of sight, kept in Archive",
                                background-color="transparent", hover-color=#8882, hidden=$(../archived != "")) {
                    on click {
                        prepend (list="/notes/Archive", from="..") {
                            - archived = $(now())
                        }
                        remove (list="/notes/Notes", key-field="added", key-value=$(../added))
                    }
                }
                button restore (icon="undo-2", margin=0, hover-text="Put it back on its shelf",
                                background-color="transparent", hover-color=#8882, hidden=$(../archived == "")) {
                    on click {
                        prepend (list="/notes/Notes", from="..") {
                            - archived = ""
                        }
                        remove (list="/notes/Archive", key-field="added", key-value=$(../added))
                    }
                }
            }
            text body (label="", markdown=true, font-size=14px, margin=0, padding=0) = ""
            tags labels (label="", vocabulary="/notes/Labels", font-size=12px, margin=0, padding=0) = ""
            enum shelf (label="", vocabulary="/notes/Shelves", hidden=$(../archived == ""), font-size=11px, margin=0, padding=0) = "inbox"
            string archived_when (label="", mutable=false, font-size=11px, font-color="#94a3b8", margin=0, padding=0,
                                  hidden=$(../archived == "")) =
                $(../archived == "" ? "" : "archived " + (days_since(../archived) <= 0 ? "today" : (days_since(../archived) == 1 ? "yesterday" : days_since(../archived) + " days ago")))
        }
    }

    div Today (hidden=true) {
        int pool = $(/notes/Notes.filter(|x| days_since(x/added) >= 7).count())
        int pick = $(pool > 0 ? random(today(), pool) : -1)
    }

    div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=14, border-style=none) {
        text header (markdown=true, margin=0, padding=0, width=1fr) = "## <icon=feather> Notes (golden)"
        text counts (label="", mutable=false, markdown=true, font-size=13px, font-color="#94a3b8", margin=0, padding=0) =
            $("**" + /notes/Notes.count() + "** on shelves · **" + /notes/Notes.filter(|x| days_since(x/added) < 7).count()
              + "** this week · **" + /notes/Archive.count() + "** archived")
    }

    tab (label="Board", hover-text="Every live note, a lane for each shelf") {
        div Resurfaced (layout="vertical", margin=0, padding=14, spacing=4, border-radius=16px,
                        background-color=$(theme/accent + "14"), border-style=$("dashed 2px " + theme/accent + "66")) {
            context theme {
                - backdrop {
                    - lamp {
                        - kind = "icon"
                        - source = "lamp-desk"
                        - color = $(accent)
                        - opacity = 0.12
                        - size = "120%"
                        - position = "right -12px center"
                    }
                }
            }
            text title (label="", mutable=false, markdown=true, font-size=13px, font-color=$(theme/accent), margin=0, padding=0) =
                $(/notes/Today/pool > 0 ? "**<icon=sparkles> Back from a while ago**" : "**<icon=sparkles> Nothing to bring back yet**")
            text body (label="", mutable=false, markdown=true, font-size=15px, margin=0, padding=0) =
                $(/notes/Today/pool > 0 ? /notes/Notes.filter(|x| x/spotlit).map(|x| x/body).first("")
                  : "Once a note is a week old, one of them comes back here each day, picked at random.")
        }

        div NewNote (layout="horizontal", alignment="center", margin=0, padding=0, spacing=8, border-style=none) {
            textbox body (label="", placeholder="a thought, an idea, a link", width=1fr, min-width=220px) = ""
            textbox kind (label="", placeholder="kind", vocabulary="/notes/Kinds", limit=1, width=120px) = "thought"
            textbox shelf (label="", placeholder="shelf", vocabulary="/notes/Shelves", limit=1, width=130px) = "inbox"
            textbox labels (label="", placeholder="tags", vocabulary="/notes/Labels", width=160px) = ""
            button add (icon="plus", label="note", margin=0) {
                on click {
                    if (cond=$(../body == "")) {
                        refuse = "write something first"
                    }
                    prepend (list="/notes/Notes", from="..") {
                        - added = $(now())
                    }
                }
            }
        }

        div Narrow (layout="horizontal", alignment="center", margin=0, padding=0, spacing=8, border-style=none) {
            textbox find (placeholder="find", narrows="/notes/Notes", by="body, labels", width=1fr, min-width=140px) = ""
            textbox labels (placeholder="tags", vocabulary="/notes/Labels", narrows="/notes/Notes", by="labels") = ""
            textbox kind (placeholder="kinds", vocabulary="/notes/Kinds", narrows="/notes/Notes", by="kind", shape="box") = ""
        }

        div (overflow-x=auto, margin=0, padding=0, border-style=none) {
            list Notes (entry=<Note>, key="added", view="board", by="shelf", movable=true, spacing=10, padding=0, border-style=none) {
                - {
                    - added = "2001-02-03"
                }
            }
        }
    }

    tab (label="Archive", hover-text="Notes put away, newest first; the arrow puts one back") {
        div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=8, border-style=none) {
            textbox find (placeholder="find", narrows="/notes/Archive", by="body, labels", width=1fr, min-width=140px) = ""
            textbox labels (placeholder="tags", vocabulary="/notes/Labels", narrows="/notes/Archive", by="labels") = ""
            textbox shelf (placeholder="shelves", vocabulary="/notes/Shelves", narrows="/notes/Archive", by="shelf", shape="box") = ""
        }
        list Archive (entry=<Note>, key="added", layout="flow", min-width=240px, spacing=10, padding=0, border-style=none,
                      window=60, sort-by=$(|x| 0 - millis_since_epoch(x/archived))) {
            - {
                - added = "2001-02-03"
            }
        }
    }

    tab (label="Shelves & tags", hover-text="The lanes of the board, the kinds of note and the tags") {
        text shelves_header (markdown=true, margin=0) = "### <icon=library> Shelves (golden)"
        list Shelves (entry=<Shelf>, key="tag", layout="vertical", spacing=6, padding=0, border-style=none) {
            - {
                - tag = "ideas (golden)"
                - name = "<icon=lightbulb> Ideas (golden)"
                - color = "#d97706 (golden)"
            }
            - {
                - tag = "later (golden)"
                - name = "<icon=book-open> Read & watch (golden)"
                - color = "#2563eb (golden)"
            }
            - {
                - tag = "someday (golden)"
                - name = "<icon=telescope> Someday (golden)"
                - color = "#7c3aed (golden)"
            }
            - {
                - tag = "golden"
            }
        }
        div NewShelf (layout="horizontal", alignment="center", margin=0, padding=0, spacing=6, border-style=none) {
            textbox tag (label="", placeholder="handle", width=110px) = ""
            textbox name (label="", placeholder="shown as", width=1fr) = ""
            textbox color (label="", view="color", width=56px) = "#6b7280"
            button add (icon="plus", label="shelf", margin=0) {
                on click {
                    if (cond=$(../tag == "")) {
                        refuse = "give it a handle"
                    }
                    if (cond=$(/notes/Shelves.filter(|x| x/tag == ../tag).count() > 0)) {
                        refuse = "there is a shelf with this handle already"
                    }
                    append (list="/notes/Shelves", from="..")
                }
            }
        }

        text kinds_header (markdown=true, margin=0) = "### <icon=shapes> Kinds (golden)"
        list Kinds (entry=<Label>, key="tag", layout="vertical", spacing=6, padding=0, border-style=none) {
            - {
                - tag = "idea (golden)"
                - name = "idea (golden)"
                - icon = "lightbulb (golden)"
                - color = "#d97706 (golden)"
            }
            - {
                - tag = "later (golden)"
                - name = "for later (golden)"
                - icon = "hourglass (golden)"
                - color = "#db2777 (golden)"
            }
            - {
                - tag = "link (golden)"
                - name = "link (golden)"
                - icon = "link (golden)"
                - color = "#2563eb (golden)"
            }
            - {
                - tag = "golden"
            }
        }

        text tags_header (markdown=true, margin=0) = "### <icon=tags> Tags (golden)"
        list Labels (entry=<Label>, key="tag", layout="vertical", spacing=6, padding=0, border-style=none) {
            - {
                - tag = "watch (golden)"
                - name = "watch (golden)"
                - icon = " (golden)"
                - color = "#dc2626 (golden)"
            }
            - {
                - tag = "golden"
            }
        }
        div NewTag (layout="horizontal", alignment="center", margin=0, padding=0, spacing=6, border-style=none) {
            textbox tag (label="", placeholder="tag", width=110px) = ""
            textbox name (label="", placeholder="shown as", width=1fr) = ""
            textbox color (label="", view="color", width=56px) = "#6b7280"
            button add (icon="plus", label="tag", margin=0) {
                on click {
                    if (cond=$(../tag == "")) {
                        refuse = "say a tag"
                    }
                    if (cond=$(/notes/Labels.filter(|x| x/tag == ../tag).count() > 0)) {
                        refuse = "this tag is there already"
                    }
                    append (list="/notes/Labels", from="..")
                }
            }
        }
    }
}
