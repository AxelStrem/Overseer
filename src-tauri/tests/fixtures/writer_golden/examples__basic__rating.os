div (hidden=true) {
    div Film (layout="horizontal", alignment="center") {
        string title (label="Film", width=240px) = ""
        int rating (label="Rated", view="icons", width=120px) = 3
        int tension (label="Tension", view="icons", icon="bolt-filled", limit=3, color=#dc2626, width=90px) = 1
    }
}

tab films (label="Films", mutable=true) {
    list Films (entry=<Film>, key="title", view="table", header=true) {
        - {
            - title = "Paddington (golden)"
            - rating = 4
            - tension = 2
        }
        - {
            - title = "Solaris (golden)"
            - rating = 5
            - tension = 2
        }
        - {
            - title = "golden"
        }
    }
    float average (label="Average rating", precision=1, mutable=false) = $(Films.map(|x| x/rating).avg())
}
