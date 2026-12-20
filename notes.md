rough notes to write down my thoughts for the language.

# moving to effects

The main idea is to add algebraic effects for the language.
Effects have this nice ability to model divergence/termination (something like koka div).
I enjoyed writing some code in the kast-language, so i want to make mauve a bit more "systems level".


The terminating feature flag currently is actually unsound and doesnt guarantee termination.
The typechecker doesnt catch infinite recursion in this case.

[Curry's paradox](https://counterexamples.org/currys-paradox.html)

```
struct W {
  f: fn W -> Number,
}

let self_app = |w: W|: w.f(w);
self_app(W { f = self_app })
```

This would be fixed with div tracking plus a positivity check on structs (a struct cant use itself on the fn arguments).
A named fn that calls itself (or unbounded loops) would get div. Everything else is terminating by default.
let is never recursive, so shadowing works (`let x = x + 1`).


The core idea of the language changes would be to self-host the language.
Using the current rust implementation as the bootstrap.
Since the language is designed to be somewhat embeddable for configurations.
This also means the self-hosted language should be able to embed itself at runtime.
Its sort of similar to eval() but the program could "sandbox" the external code via effects.
For example making sure the external code is terminating.


This should let us make sort of a hybrid language where it would act as its own package manager,
where the packages are reproducible pure code like nix.
And since its a bit more systems level we'd avoid using bash glue as build scripts.


The "packages" and libraries would be very similar then. So you could put it somewhere in the filesystem and PATH to be ran. If it has a main.


some cursed ideas:
- being able to use arbitrary packaged executables as a library in the language?
- fetching dependencies at runtime. (Need to be very careful with checksums from lockfile. Spooky for security LUL)

# no overlays

One of the things i want to get rid of from the nix-like idea is overlays.
They are kind of a hack for getting a single source for multiple depending packages.


Id probably model packages as functions that use reader style effects instead.
It gives a bit more granural control for overriding dependencies,
without being as verbose as direct arguments.

```
struct Cc {
  name: String
}

mod toolchain {
  effect fn cc() -> Cc;
}

use toolchain.cc;
let openssl = ||: Package {name = "openssl", builder = cc().name, ...};

let pkgs = ||: (
  # this should be a hashmap instead
  Pkgs { openssl = openssl() }
);

(
  with toolchain.cc = ||: Cc { name = "gcc" };
  pkgs()
)
```

# syntax stuff
ops are either fn or ctl, decided in the effect decl.
a fn op is just a ctl op where the handler always calls k at the end.

```
effect fn get_env(name: String) -> String;
effect ctl fail(msg: String) -> a;

(
  with get_env = |name|: ...;
  with fail = |msg, k|: ...;
  body
)
```

with works like let, it handles everything after it until the end of the ().
similar to what kast does.


thunks remember the handler they were made in, so laziness still works.
handlers for ctl ops force their result, they need to know if it aborted.
k can only be called once.


effect rows use with, like `fn String -> String with get_env`, and get inferred if you leave it out.
an effect is a single op, so overriding one never needs forwarding the rest.
mods group effects, `with io` means every effect in the io mod.

```
mod io {
  effect fn read(path: Path) -> String;
  effect fn write(path: Path, data: String) -> Unit;
}

fn build(pkg: Package) -> Path with io = ...;
```

# influences
- Nix/NixOS
- Rust
- [Kast](https://kast-lang.org/)
- [Koka whitepaper](https://arxiv.org/pdf/1406.2061)
