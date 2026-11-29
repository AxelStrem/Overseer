tab tiers (label="Best Food, Ranked", mutable=true) {
    div (hidden=true) {
        div Tier {
            string tag = ""
            string colour = "#cbd5e1"
        }

        div Food (layout="vertical", spacing=2, width=110px, background-color=#ffffff, border-style=solid 1px #e2e8f0, border-radius=8px) {
            context hide-labels = true
            context theme {
                - text = "#1e293b"
            }
            string emoji (font-size=32px) = ""
            string name (font-weight=bold) = ""
            enum tier (vocabulary="/tiers/Tiers", hidden=true) = ""
        }
    }

    list Tiers (entry=<Tier>, key="tag", hidden=true) {
        - {
            - tag = "A (golden)"
            - colour = "#ffbf7f (golden)"
        }
        - {
            - tag = "B (golden)"
            - colour = "#ffdf7f (golden)"
        }
        - {
            - tag = "C (golden)"
            - colour = "#bfff7f (golden)"
        }
        - {
            - tag = "D (golden)"
            - colour = "#7fdfff (golden)"
        }
        - {
            - tag = "F (golden)"
            - colour = "#cbd5e1 (golden)"
        }
        - {
            - tag = "golden"
        }
    }

    list Ranked (entry=<Food>, key="name", view="board", by="tier", layout="vertical", movable=true) {
        - {
            - emoji = "🍜 (golden)"
            - name = "Ramen (golden)"
            - tier = ""
        }
        - {
            - emoji = "🌮 (golden)"
            - name = "Tacos (golden)"
            - tier = ""
        }
        - {
            - emoji = "🍣 (golden)"
            - name = "Sushi (golden)"
            - tier = ""
        }
        - {
            - emoji = "🥟 (golden)"
            - name = "Dumplings (golden)"
            - tier = ""
        }
        - {
            - emoji = "🍔 (golden)"
            - name = "Burger (golden)"
            - tier = ""
        }
        - {
            - emoji = "🍛 (golden)"
            - name = "Curry (golden)"
            - tier = ""
        }
        - {
            - emoji = "🌯 (golden)"
            - name = "Burrito (golden)"
            - tier = ""
        }
        - {
            - emoji = "🍲 (golden)"
            - name = "Pho (golden)"
            - tier = ""
        }
        - {
            - emoji = "🍟 (golden)"
            - name = "Fries (golden)"
            - tier = ""
        }
        - {
            - emoji = "🧆 (golden)"
            - name = "Falafel (golden)"
            - tier = ""
        }
        - {
            - emoji = "🥪 (golden)"
            - name = "Toastie (golden)"
            - tier = ""
        }
        - {
            - emoji = "🥯 (golden)"
            - name = "Bagel (golden)"
            - tier = ""
        }
        - {
            - emoji = "🥞 (golden)"
            - name = "Pancakes (golden)"
            - tier = ""
        }
        - {
            - emoji = "🥣 (golden)"
            - name = "Porridge (golden)"
            - tier = ""
        }
        - {
            - emoji = "🥗 (golden)"
            - name = "Salad (golden)"
            - tier = ""
        }
        - {
            - emoji = "🫒 (golden)"
            - name = "Olives (golden)"
            - tier = ""
        }
        - {
            - emoji = "🍥 (golden)"
            - name = "Marzipan (golden)"
            - tier = ""
        }
        - {
            - emoji = "🍬 (golden)"
            - name = "Liquorice (golden)"
            - tier = ""
        }
        - {
            - name = "golden"
        }
    }

    text unranked_header = "### Unranked (golden)"

    list Unranked (entry=<Food>, key="name", layout="horizontal", spacing=6, movable=true) {
        - {
            - emoji = "🍩 (golden)"
            - name = "Donut (golden)"
        }
        - {
            - emoji = "🍦 (golden)"
            - name = "Ice Cream (golden)"
        }
        - {
            - name = "golden"
        }
    }
}
