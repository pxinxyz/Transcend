# Language server installation

Version checks and the install command configure Tokio to kill the immediate child when its handle is dropped. This makes the existing timeout cancel that process. Descendant processes launched independently by a package manager may have their own lifetimes.
