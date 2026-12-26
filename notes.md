rough notes to write down my thoughts for the language.

# why

The ideal goal for the language is to have an improved nix-like.
One of the painpoints of nix is bad errors due to dynamic typing.
Nix is quite slow too.

Package managers should not generally have turing complete languages for packaging.
You do want it to be deterministic and reproducible so it works across machines.

For **total** (always terminates/stops eventually) languages tree walking is actually quite fast, faster than compiling generally.
In the case with configurations you always run from the source.
So you have to include the compile time in the performance metrics.

So okay we just do typed nix and implement the package manager in a real language right?
That was my initial plan, just embed a total typed functional language into rust.
We can take it one step further through algebraic effects.

when you have a function like:
```
fn add(x: Number, y: Number) -> Number = (
  x + y
);
```

This function is deterministic. You know it will return a number every time you call it.
But lets say we introduce a while loop:
```
fn add(x: Number, y: Number) -> Number = (
  while true then ();
  x + y
);
```

this will never return. So if you saw the type ``fn(Number, Number) -> Number`` somewhere in your code.
You would not know that it hangs forever.
How you would combat this is typing the effects, also known as **effect rows**.

``fn(Number, Number) -> Number with div``

Effects have this nice ability to model divergence/termination. They fit nicely into the HM typechecker (kokas whitepaper proposed this).
The typechecker can essentially infer the effects nicely so you dont need to explicitly annotate them always.

I enjoyed writing some code in the kast-language, so i want to make mauve a bit more "systems level".
And via effects we can restrict the language to a total subset. This i think is quite cool for the nix-like usecase.

If we self-host the language, have a compiled backend and a tree-walked backend.
Then expose the tree-walker as an library; what we get is an embedded language in itself.
A self-embedded language which you can restrict to be total.
Effects can be used for other restrictions too, but termination is the main concern.

This makes it possible to write a package manager in the non-terminating code and compile it to something fast.
Then use the same language for packaging apps in a nix like fashion. And that user side code gets interpreted by the tree-walker.

I think this is quite an unique and an interesting approach for a language.
If we take that one step further we can define the languages own libraries in the same way as packaged binaries and use the same package manager for both.
In theory making it possible to wrap binaries as libraries to use in programs cleanly. Ffmpeg for example.

For really overscoping it if there was a linux distribution for the language like NixOS.
That package path could be skipped and use the "nix store". That should let you deduplicate deps and reduce a lot of build work.
So language libraries and system packages live in the same place which is quite cool
 
# moving to effects


The terminating feature flag currently is actually unsound and doesnt guarantee termination.
The typechecker doesnt catch infinite recursion in this case.

[Curry's paradox](https://counterexamples.org/currys-paradox.html)

```
struct W {
  f: fn(W) -> Number,
}

let self_app = |w: W|: w.f(w);
self_app(W { f = self_app })
```

This would be fixed with div tracking plus a positivity check on structs (a struct cant use itself on the fn arguments).
A named fn that calls itself (or unbounded loops) would get div. Everything else is terminating by default.
let is never recursive, so shadowing works (`let x = x + 1`).

I kind of want to get rid of recursive let bindings. Because it lets the total subset infer it faster (it can assume its not div).
The total subset cares more about compile time. Named functions allow for recursion.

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

let openssl = ||: Package {name = "openssl", builder = ~toolchain.cc().name, ...};

let pkgs = ||: (
  // this should be a hashmap instead
  Pkgs { openssl = openssl() }
);

(
  let ~toolchain.cc = ||: Cc { name = "gcc" };
  pkgs()
)
```

# syntax stuff
effects are either fn or ctl, decided in the def.
a fn effect is just a ctl effect where the handler always calls k at the end.

~ is basically a context/scope where you can access effect handlers. Koka calls it "evidence passing" which doesnt explain it well imo.
Kast has something like @context but its a bit verbose imo. I picked ~ since its similar to bash tilde. So you can just ``~get_env`` if its defined.
And you define the handlers using ``let ~handler``.

```
effect fn get_env(name: String) -> String;
effect ctl fail(msg: String) -> a;

(
  let ~get_env = |name|: ...;
  let ~fail = |msg, k|: ...;
  body
)
```

thunks remember the context they were made in, so laziness still works.
handlers for ctl effects force their result, they need to know if it aborted.
k can only be called once.

effect rows use with, like `fn(String) -> String with get_env`, and get inferred if you leave it out.
mods group effects, `with io` means every effect in the io mod.

```
mod io {
  effect fn read(path: Path) -> String;
  effect fn write(path: Path, data: String) -> Unit;
}

fn build(pkg: Package) -> Path with io = ...;
```

generic structs.
Using type application syntax. Same as function application.
also partial application/currying for it could be interesting later?

array type expr could be made ``[len](ty)`` to be consistent with the idea of type application.

but this is the main idea for now:
```
struct Config(a, b) {
  arr: [a],
  name: b,
};

Config(Number, String) {
  arr = [10, 10],
  name = "forsen",
}
```

# natives

natives get declared in std with a native keyword and the host provides the implementation.
you can pick to expose the native directly with pub/whatever syntax it ends up being.
so theres no globals. natives are just functions which get "injected" into the module.

```
// std/io
native effect read;
native effect write;

native fn print_raw(s: String) -> () with write;
pub fn print(s: String) -> () with write = print_raw(s);

// std/math
pub native fn sqrt(x: Number) -> Number;
```

native effects are effects without any handler.
the host decides if they are allowed or not.
it could could allow read but not write for example.
natives like sqrt dont have any effects so they are pure and can still be lazy.

effects the compiler knows about like div and mut (and maybe alloc later) live in core.
core is always there even without std, std just depends on it.
the compiler finds them by path like ``core.div`` and the prelude re-exports them so you just write ``with div``.
i thought about putting natives in ~ too, but ~ should only be for stuff the caller provides.

# influences
- Nix/NixOS
- Rust
- [Kast](https://kast-lang.org/)
- [Koka whitepaper](https://arxiv.org/pdf/1406.2061)
