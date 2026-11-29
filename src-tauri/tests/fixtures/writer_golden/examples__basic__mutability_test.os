int A (mutable=true) = 67
int B (mutable=false) = 11
int C (mutable="guarded") = 12
int D = 7

list L (mutable=true, entry=int) {
    - 21
}

div dr {

    button Prev (label="Update") {
        on click {
            set (path="/dr/E") = 20

        }
    }

    int E (mutable="guarded") = 11
   // timestamp selected_date (mutable="guarded", precision="day") = "2025-09-23"

}
