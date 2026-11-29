div (hidden=true) {
    div Card (layout="vertical", width=220px, padding=12, border-style="solid 1px #cbd5e1", border-radius=8px) {
        string title = ""
        int unread (hidden=true) = 0

        string count (on-top=true, anchor="top right", offset-x=50%, offset-y=-50%, hidden=$(unread == 0), background-color="#dc2626", font-color="#ffffff", font-weight="bold", border-radius=10px, padding="2px 8px") = $(unread)
    }
}

tab placement (label="Placement", mutable="guarded") {
    int done (label="Done, %") = 41

    list Inboxes (entry=<Card>, key="title", layout="horizontal", spacing=24) {
        - {
            - title = "Chat (golden)"
            - unread = 1
        }
        - {
            - title = "golden"
        }
    }

    div bar (width=400px, height=12px, padding=0, background-color="#e2e8f0", border-radius=6px, margin-top=24) {
        div marker (on-top=true, anchor="left", offset-x=$(done * 4), width=4px, height=24px, padding=0, background-color="#0f172a") { }
    }

    button more (label="Further") {
        on click {
            inc (path="/placement/done", by=10)
        }
    }

    div note (border-style="solid 1px #cbd5e1", padding=12, margin-top=24, offset-x=16, offset-y=8) {
        string said = "Drawn 16px right and 8px down, with nothing around it moved (golden)"
    }
}
