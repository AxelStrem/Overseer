<shopping/shopping_template.os/shopping> shopping {
    - Selected {
        - selected_shop = "lidl"
    }
    - Shops {
        - {
            - tag = "lidl"
            - name = "Lidl"
            - color = "#0e8a16"
        }
        - {
            - tag = "edeka"
            - name = "Edeka"
            - color = "#1d76db"
        }
        - {
            - tag = "dm"
            - name = "dm"
            - color = "#8250df"
        }
        - {
            - tag = "ikea"
            - name = "IKEA"
            - color = "#bf6b00"
        }
    }
    - List {
        - {
            - added = "2026-08-11T09:00:00Z"
            - handle = "milk"
            - amount = 2
        }
        - {
            - added = "2026-08-11T09:01:00Z"
            - handle = "bread"
            - amount = 1
            - commentary = "the seeded one"
        }
        - {
            - added = "2026-08-11T09:02:00Z"
            - handle = "screws"
            - amount = 20
        }
        - {
            - added = "2026-08-11T09:03:00Z"
            - handle = "toothpaste"
            - amount = 1
        }
    }
    - Types {
        - {
            - handle = "milk"
            - name = "Milk"
            - shops = "lidl,edeka"
        }
        - {
            - handle = "bread"
            - name = "Bread"
            - shops = "lidl,edeka"
        }
        - {
            - handle = "screws"
            - name = "Screws, 4x40"
            - shops = "ikea"
        }
        - {
            - handle = "toothpaste"
            - name = "Toothpaste"
            - shops = "dm,edeka"
        }
    }
}
