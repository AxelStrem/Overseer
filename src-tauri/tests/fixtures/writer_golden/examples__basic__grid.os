tab week (label="Week", mutable=true) {
    div (hidden=true) {
        div Shift (layout="vertical", spacing=2) {
            string who = ""
            int hours = 0
        }
    }

    grid Rota (entry=<Shift>, columns=5, rows=3) {
        - A1 {
            - who = "Ann (golden)"
            - hours = 9
        }
        - B1 {
            - who = " (golden)"
            - hours = 1
        }
        - C1 {
            - who = " (golden)"
            - hours = 1
        }
        - D1 {
            - who = " (golden)"
            - hours = 1
        }
        - E1 {
            - who = " (golden)"
            - hours = 1
        }
        - A2 {
            - who = " (golden)"
            - hours = 1
        }
        - B2 {
            - who = " (golden)"
            - hours = 1
        }
        - C2 {
            - who = "Bob (golden)"
            - hours = 7
        }
        - D2 {
            - who = " (golden)"
            - hours = 1
        }
        - E2 {
            - who = " (golden)"
            - hours = 1
        }
        - A3 {
            - who = " (golden)"
            - hours = 1
        }
        - B3 {
            - who = " (golden)"
            - hours = 1
        }
        - C3 {
            - who = " (golden)"
            - hours = 1
        }
        - D3 {
            - who = " (golden)"
            - hours = 1
        }
        - E3 {
            - who = " (golden)"
            - hours = 1
        }
    }

    grid Steps (entry=int, columns=7, rows=2, header=false) {
        - A1 = 8201
        - B1 = 10401
        - C1 = 1
        - D1 = 1
        - E1 = 1
        - F1 = 1
        - G1 = 1
        - A2 = 1
        - B2 = 1
        - C2 = 1
        - D2 = 6101
        - E2 = 1
        - F2 = 1
        - G2 = 1
    }

    div (layout="horizontal") {
        int hours (label="Hours") = $(Rota.cells().sum(|s| s/hours))
        int wednesday (label="Wednesday") = $(Rota.column(2).sum(|s| s/hours))
        int first_shift (label="First shift") = $(Rota.row(0).sum(|s| s/hours))
        int steps (label="Steps") = $(Steps.cells().sum())
        int monday (label="Monday") = $(Steps.at(0, 0))
    }

    button cover (label="Cover Friday morning") {
        on click {
            set (path="../Rota[4,0]/who") = "Cleo"
            set (path="../Rota/E1/hours") = 4
        }
    }
}
