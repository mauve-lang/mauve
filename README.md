
<p align="center">
Mauve
</p>

<p align="center">
Experimental programming language
</p>

Current syntax example:

```haskell
struct Dependency {
  name: String,
  version: String,
}

struct Package {
  name: String,
  edition: String,
  dependencies: [Dependency],
}

effect fn version(name: String) -> String;

let mk_dep = |name|: Dependency {
  name,
  version = ~version(name),
};

(
  let ~version = |name|: if name == "serde" then "1.0" else "*";

  Package {
    name = "mauve",
    edition = "2024",

    dependencies = [
      mk_dep("logos"),
      mk_dep("serde"),
      mk_dep("miette"),
    ],
  }
)
```

