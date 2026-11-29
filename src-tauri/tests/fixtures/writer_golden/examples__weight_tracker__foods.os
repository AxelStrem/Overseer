// Food catalog: the single source of nutritional data for the calorie tracker.
// -
// Every food is identified by a readable string `handle`, which is what a consumed-food
// record in the tracker stores alongside an amount. Records keep nothing else, so a meal
// entry stays two lines and correcting a food's macros here fixes every record at once.
// -
// Values are stored per 100 g - that is what nutrition labels print, and it is the side
// that carries the defaults. The per-portion figures are derived from `portion_weight`,
// so a food only ever states the numbers it actually knows.
// -
// Anything omitted falls back to the template defaults below. They are deliberately
// plausible rather than accurate: a food with no salt figure reads as lightly salted
// instead of as salt-free, which keeps totals honest-ish until the real number is filled in.
// -
// Formatting note: this leading block is deliberately contiguous. A bare "//" line is
// dropped on save, and a blank line between leading comment blocks is hoisted to the top
// of the file. See the ignored tests in src-tauri/tests/it/comment_trivia.rs.

tab food_catalog (label="Food Catalog", mutable=true) {

    text header = "# Food Catalog (golden)"

    div (hidden=true) {


        // One tag that a food can carry: the handle it is stored as, what to call it, and what
        // colour to draw it.
        div Label (layout="horizontal", margin=0, spacing=6, alignment="center") {
            string tag (label="", width=25%) = ""
            string name (label="", width=45%) = ""
            string colour (label="", view="color", width=30%) = "#6b7280"
        }

        div Food (layout="vertical", margin=0) {
            string handle (label="Handle", width=15%) = "unnamed"
            string name (label="Name", width=25%) = ""
                // The part of the name that is not the name: a flavour, a cut, a crust, how it was
                // cooked. "Paloma ice cream (pistachio & crushed chocolate)" is one food whose
                // name is three words and whose qualifier is four, and on a card the whole thing
                // wrapped four times and left the row mostly empty.
                //
                // Shown smaller and under the name, so a card reads as one thing with a note
                // rather than as a sentence. Empty for most foods, and then nothing is drawn.
                string sub_name (label="Also", width=30%) = ""
            float portion_weight (label="Portion", suffix=" g", precision=0) = 100

            // What this food is, as chips. Empty is a perfectly good answer - it means nobody
            // has decided yet, not that the food is none of these.
            tags labels (label="Tags", vocabulary="food_catalog/Labels", width=40%) = ""

            // Per 100 g - the canonical side. Defaults live here.
            div per_100g (label="Per 100 g", layout="horizontal", margin=0) {
                float calories (label="kcal", precision=0) = 100
                float protein (label="Protein", suffix=" g", precision=1) = 5
                float fat (label="Fat", suffix=" g", precision=1) = 5
                float saturated_fat (label="Sat. Fat", suffix=" g", precision=1) = 1
                float trans_fat (label="Trans Fat", suffix=" g", precision=1) = 0
                float carbs (label="Carbs", suffix=" g", precision=1) = 10
                float sugar (label="Sugar", suffix=" g", precision=1) = 2

                // Of that sugar, how much was put there rather than grown there.
                //
                // The figure the guidance is actually about. WHO's ten per cent of energy means
                // *free* sugars - what is added, plus honey, syrup and juice - and counts the
                // sugar in whole and dried fruit, and the lactose in milk, as none of its
                // business. Measured against total sugar the limit is meaningless: a day with
                // 240 g of dried prunes in it read four times over, and almost all of that was
                // sugar the guidance excludes.
                //
                // Unset by default, falling back to two fifths of the total. A European label
                // gives "of which sugars" and nothing more, so for most foods this has to be
                // estimated - and while every food is unstated, two fifths of everything is
                // arithmetically the same as leaving the limit at total sugar and raising it to
                // 125 g. That is the point of the fallback: it costs nothing to add and it
                // improves one food at a time.
                //
                // Where it errs is not evenly. Whole and dried fruit are nought and read as two
                // fifths; confectionery is nearly all of it and reads as two fifths as well. So
                // the foods worth a real figure first are the sweetest and the fruitiest - the
                // ones at the top of a day's sugar, either way.
                float sugar_added (label="Added sugar", suffix=" g", precision=1, fallback=$(sugar * 0.4)) = null
                float fibre (label="Fibre", suffix=" g", precision=1) = 1
                float salt (label="Salt", suffix=" g", precision=2) = 0.2
                float vitamin_d (label="Vit. D", suffix=" µg", precision=1) = 0.1
                float calcium (label="Calcium", suffix=" mg", precision=0) = 25
                float iron (label="Iron", suffix=" mg", precision=1) = 0.8
                float potassium (label="Potassium", suffix=" mg", precision=0) = 180

                // Neither is nutrition exactly, and both are worth a column anyway: they are
                // the two things in food that change how a day goes rather than what it was
                // worth. Zero by default because zero is the truth for nearly everything -
                // only coffee, tea, a few soft drinks and anything alcoholic say otherwise.
                float caffeine (label="Caffeine", suffix=" mg", precision=0) = 0
                float alcohol (label="Alcohol", suffix=" g", precision=1) = 0
            }

            // Per portion - always derived, never stored.
            div per_portion (label="Per portion", layout="horizontal", margin=0) {
                float calories (label="kcal", precision=0) = $(per_100g/calories * portion_weight * 0.01)
                float protein (label="Protein", suffix=" g", precision=1) = $(per_100g/protein * portion_weight * 0.01)
                float fat (label="Fat", suffix=" g", precision=1) = $(per_100g/fat * portion_weight * 0.01)
                float saturated_fat (label="Sat. Fat", suffix=" g", precision=1) = $(per_100g/saturated_fat * portion_weight * 0.01)
                float trans_fat (label="Trans Fat", suffix=" g", precision=1) = $(per_100g/trans_fat * portion_weight * 0.01)
                float carbs (label="Carbs", suffix=" g", precision=1) = $(per_100g/carbs * portion_weight * 0.01)
                float sugar (label="Sugar", suffix=" g", precision=1) = $(per_100g/sugar * portion_weight * 0.01)
                float sugar_added (label="Added sugar", suffix=" g", precision=1) = $(per_100g/sugar_added * portion_weight * 0.01)
                float fibre (label="Fibre", suffix=" g", precision=1) = $(per_100g/fibre * portion_weight * 0.01)
                float salt (label="Salt", suffix=" g", precision=2) = $(per_100g/salt * portion_weight * 0.01)
                float vitamin_d (label="Vit. D", suffix=" µg", precision=1) = $(per_100g/vitamin_d * portion_weight * 0.01)
                float calcium (label="Calcium", suffix=" mg", precision=0) = $(per_100g/calcium * portion_weight * 0.01)
                float iron (label="Iron", suffix=" mg", precision=1) = $(per_100g/iron * portion_weight * 0.01)
                float potassium (label="Potassium", suffix=" mg", precision=0) = $(per_100g/potassium * portion_weight * 0.01)
                float caffeine (label="Caffeine", suffix=" mg", precision=0) = $(per_100g/caffeine * portion_weight * 0.01)
                float alcohol (label="Alcohol", suffix=" g", precision=1) = $(per_100g/alcohol * portion_weight * 0.01)
            }
        }
    }

    // Editable draft for a new food. Fill it in, press Add, and it is appended to the
    // catalog below; the draft keeps its values so a near-identical food is quick to add.
    div NewFood (border-style=solid 1px gray, layout="vertical", margin=8) {
        text new_header = "### Add a food (golden)"
        <Food> draft {
            - handle = "new_food (golden)"
            - name = "New Food (golden)"
            - sub_name = " (golden)"
            - portion_weight = 100.5
            div per_100g {
                - calories = 100.5
                - protein = 5.5
                - fat = 5.5
                - saturated_fat = 1.5
                - trans_fat = 0.5
                - carbs = 10.5
                - sugar = 2.5
                - sugar_added = 0.5
                - fibre = 1.5
                - salt = 0.7
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 0.5
                - alcohol = 0.5
            }
        }
        button add (label="Add to catalog", margin=0) {
            on click {
                append (list="/food_catalog/Catalog", template="<draft>")
            }
        }
    }


    text labels_header = "## Tags (golden)"

    // What a food can be marked as.
    //
    // Kept here rather than in the tracker because the tags belong to the food: a record of
    // eating something stores a handle and an amount, and everything else about it is looked up.
    // The tracker mounts this list to draw the chips, the same way it mounts the catalogue for
    // the macros.
    //
    // `vegan` and `vegetarian` are both put on a vegan food rather than one implying the other.
    // Nothing here knows that vegan is narrower, so a search for vegetarian food would otherwise
    // miss every vegan one - and the reader would have to remember the implication.
    //
    // `alcohol` and `caffeine` are the odd pair: `per_100g` already carries both as numbers, so
    // these say nothing new. They are here to be *read* - a chip on a row, a filter by eye - and
    // they were set from those numbers rather than typed, so the two agree. If one is ever
    // changed without the other they will not, and the number is the one to believe.
    list Labels (entry=<Label>, key="tag", layout="vertical", spacing=1) {
        - {
            - tag = "vegan (golden)"
            - name = "vegan (golden)"
            - colour = "#0e8a16 (golden)"
        }
        - {
            - tag = "meat (golden)"
            - name = "meat (golden)"
            - colour = "#b71c1c (golden)"
        }
        - {
            - tag = "fish (golden)"
            - name = "fish (golden)"
            - colour = "#0277bd (golden)"
        }
        - {
            - tag = "dairy (golden)"
            - name = "dairy (golden)"
            - colour = "#f9a825 (golden)"
        }
        - {
            - tag = "alcohol (golden)"
            - name = "alcohol (golden)"
            - colour = "#6a1b9a (golden)"
        }
        - {
            - tag = "caffeine (golden)"
            - name = "caffeine (golden)"
            - colour = "#5d4037 (golden)"
        }
        - {
            - tag = "golden"
        }
    }

    list Catalog (entry=<Food>, key="handle", layout="vertical", width=100%) {
        - {
            - handle = "chicken_wrap (golden)"
            - name = "Chicken Wrap (golden)"
            - sub_name = " (golden)"
            - portion_weight = 300.5
            - labels = ""
            div per_100g {
                - calories = 137.5
                - protein = 9.5
                - fat = 8.2
                - saturated_fat = 1.5
                - trans_fat = 0.5
                - carbs = 6.8
                - sugar = 1.8
                - sugar_added = 0.5
                - fibre = 2.2
                - salt = 0.61
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 0.5
                - alcohol = 0.5
            }
        }
        - {
            - handle = "coffee_latte (golden)"
            - name = "Coffee Latte (golden)"
            - sub_name = " (golden)"
            - portion_weight = 250.5
            - labels = ""
            div per_100g {
                - calories = 80.5
                - protein = 0.5
                - fat = 10.5
                - saturated_fat = 2.5
                - trans_fat = 0.5
                - carbs = 20.5
                - sugar = 5.5
                - sugar_added = 0.5
                - fibre = 0.5
                - salt = 0.5
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 33.5
                - alcohol = 0.5
            }
        }
        - {
            - handle = "pizza_slice (golden)"
            - name = "Pizza Slice (golden)"
            - sub_name = " (golden)"
            - portion_weight = 125.5
            div per_100g {
                - calories = 340.5
                - protein = 3.5
                - fat = 12.5
                - saturated_fat = 4.5
                - trans_fat = 0.5
                - carbs = 62.5
                - sugar = 3.5
                - sugar_added = 0.5
                - fibre = 3.5
                - salt = 1.5
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 0.5
                - alcohol = 0.5
            }
        }
        - {
            - handle = "potato_salad (golden)"
            - name = "Potato Salad (golden)"
            - sub_name = " (golden)"
            - portion_weight = 200.5
            div per_100g {
                - calories = 150.5
                - protein = 5.5
                - fat = 5.5
                - saturated_fat = 1.5
                - trans_fat = 0.5
                - carbs = 5.5
                - sugar = 1.5
                - sugar_added = 0.5
                - fibre = 10.5
                - salt = 1.5
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 0.5
                - alcohol = 0.5
            }
        }
        - {
            - handle = "banana (golden)"
            - name = "Banana (golden)"
            - sub_name = " (golden)"
            - portion_weight = 118.5
            - labels = ""

            // Per 100 g - the canonical side. Defaults live here.
            div per_100g {
                - calories = 89.5
                - protein = 1.6
                - fat = 0.5
                - saturated_fat = 1.5
                - trans_fat = 0.5
                - carbs = 23.4
                - sugar = 2.5
                - sugar_added = 0.5
                - fibre = 1.5
                - salt = 0.7
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 0.5
                - alcohol = 0.5
            }
        }
        - {
            - handle = "golden"
        }
    }
}
