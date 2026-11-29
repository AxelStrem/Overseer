div (hidden=true) {
    div Card (border-style=solid 1px gray, padding=8, margin=4) {
        string title (label="") = ""
        string note (label="Note") = "plain"
        int size (label="Size") = 1
    }
    div Fancy (border-style=solid 2px #d97706) {
        string note (font-weight="bold") = "fancy"
        string ribbon (label="Ribbon") = "gold"
    }
    div Big {
        int size = 3
    }

    div Food (layout="horizontal") {
        string handle (label="Handle", width=20%) = ""
        string name (label="Name", width=40%) = ""
        float kcal (label="kcal per 100 g", width=40%) = 100
    }
    div Meal (layout="horizontal") {
        string handle (hidden=true) = ""
        string name (label="", width=40%) = ""
        float kcal (hidden=true) = 0
        float grams (label="Grams", width=30%) = 100
        float eaten (label="kcal", width=30%, precision=0, mutable=false) = $(grams * kcal * 0.01)
    }
}

tab cards (label="Cards", mutable=true) {
    <Card> plain {
        - title = "Card (golden)"
        - note = "plain (golden)"
        - size = 2
    }
    <Card, Fancy> fancy {
        - title = "Card, Fancy (golden)"
        - note = "fancy (golden)"
        - size = 2
        - ribbon = "gold (golden)"
    }
    <Card, Fancy, Big> all {
        - title = "Card, Fancy, Big (golden)"
        - note = "and a note of its own (golden)"
        - size = 4
        - ribbon = "gold (golden)"
    }
}

tab meals (label="Meals", mutable=true) {
    float total (label="Eaten", suffix=" kcal", precision=0, mutable=false) = $(Meals.sum(|x| x/eaten))

    list Meals (entry=<Meal>, layout="vertical") {
        - <Catalog/[bread]> {
            - handle = "bread (golden)"
            - name = "Bread (golden)"
            - kcal = 250.5
            - grams = 100.5
        }
        - {
            - handle = " (golden)"
            - name = "Soup (golden)"
            - kcal = 40.5
            - grams = 300.5
        }
        - { }
    }

    string picked (label="Food to add") = "butter (golden)"

    button add (label="Add a meal") {
        on click {
            append (list="../Meals", with=$("Catalog/[" + ../picked + "]"))
        }
    }

    text catalogue = "### Catalogue (golden)"

    list Catalog (entry=<Food>, key="handle", layout="vertical") {
        - {
            - handle = "bread (golden)"
            - name = "Bread (golden)"
            - kcal = 250.5
        }
        - {
            - handle = "butter (golden)"
            - name = "Butter (golden)"
            - kcal = 717.5
        }
        - {
            - handle = "golden"
        }
    }
}
