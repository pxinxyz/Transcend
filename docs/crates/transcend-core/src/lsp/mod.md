# Language server queries

Definition, references and hover resolve positions in a blocking task. A usable position can go directly to a live server. If the server is unavailable, fallback work runs off the async executor with a supplied name or the identifier at the requested position. An unidentified token yields an input error. Cold definition retries stop if the server closes.
