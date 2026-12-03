<projects/project_definition.os/definition> definition {
    - description = "A document editor and the parser under it, released as an alpha and then a beta.\n\n**Checking work.** `cargo test` in `{editor}` for the parser, and the page opened against `{samples}` for anything a person sees.\n\n**What has bitten before.** A block after a value closes it early, so every parser change is run over the samples too. (golden)"
    - repos_header = "## Repositories (golden)"
    - Repos {
        - {
            - name = "website (golden)"
            - about = "The site the releases are announced on (golden)"
            - url = " (golden)"
            - branch = " (golden)"
        }
        - {
            - name = "golden"
        }
    }
    - places_header = "## Places (golden)"
    - Places {
        - {
            - name = "golden"
        }
    }
    - tools_header = "## Tools (golden)"
    - Tools {
        - {
            - file = "tools/setup.sh (golden)"
            - systems = ""
            - setup = false
            - sha256 = "3c8e1f4a7b2d5e9c0f6a3b8d1e4f7a2c5b9e0d3f6a1c4b7e2d5f8a9c0b3e6d1f (golden)"
        }
        - {
            - file = "golden"
        }
    }
    - uses_header = "## Uses (golden)"
    list Uses {
        - {
            - name = "golden"
        }
    }
    - summary_header = "## To the projects that use it (golden)"
    - summary = "The parser is a library other projects read documents with: `editor/src/parse.rs`, documented in `editor/docs/parser.md`. A document it reads wrongly is filed here. (golden)"
    - systems = ""
    - settings = "{\"effort\": \"medium\"} (golden)"
}
