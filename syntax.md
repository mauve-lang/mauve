```haskell
ident = r/[a-z_][a-zA-Z0-9_]*/ ;
number = r/[0-9]+(\.[0-9]+)?/ ;
string = r/"([^"\\]|\\.)*"/ ;
comment = r/\/\/[^\n]*/ | r/\/\*([^*]|\*+[^*\/])*\*+\// ;
bool = "true" | "false" ;
literal = number | string | bool ;

def = struct_def
    | fn_def
    | effect_def ;

program = def* seq ;

type_ident = r/[A-Z][a-zA-Z0-9_]*/ ;

struct_field = ident ":" type_expr ;
struct_fields = struct_field ("," struct_field)* ;
struct_body = "{" struct_fields? "}" ;
field = ident constraint? ("=" expr)? ;

struct_expr = type_ident "{" (field ("," field)* ","?)? "}" ;
struct_def = "struct" type_ident struct_body ;

fn_param = ident constraint ;
fn_params = "(" (fn_param ("," fn_param)* ","?)? ")" ;
fn_def = "fn" ident fn_params ("->" type_expr)? ":" expr ";" ;

effect_kind = "fn" | "ctl" ;
effect_def = "effect" effect_kind ident fn_params "->" type_expr ";" ;

list_type = "[" type_expr "]" ;
param_types = "(" (type_expr ("," type_expr)* ","?)? ")" ;
lambda_type = "fn" param_types "->" type_expr ;
unit_type = "()" ;
ref_type = "&" type_expr ;

constraint = ":" type_expr ;

type_expr = unit_type
          | "(" type_expr ")"
          | type_ident
          | list_type
          | lambda_type
          | ref_type ;

expr = if_expr
     | while_expr
     | lambda
     | cmp ;

cmp = add (("==" | "!=" | "<" | ">" | "<=" | ">=") add)? ;
add = mul (("+" | "-") mul)* ;
mul = unary (("*" | "/") unary)* ;
unary = ("-" | "!" | "&") unary
      | postfix ;

call = "(" (expr ("," expr)* ","?)? ")" ;
access = "." ident ;
postfix = atom (call | access | "^")* ;

context_path = "~" ident ("." ident)* ;

atom = context_path
     | ident
     | literal
     | group
     | list
     | struct_expr ;

if_expr = "if" expr ":" group "else" (group | if_expr) ;
while_expr = "while" expr ":" group ;

lambda_param = ident constraint? ;
lambda = "|" (lambda_param ("," lambda_param)*)? "|" ":" expr ;

bind = "let" "mut"? (ident | context_path) constraint? "=" expr ;
assign = ident "=" expr ;
store = postfix "^" "=" expr ;

stmt = bind
     | assign
     | store
     | expr ;

seq = (stmt ";")* expr? ;

group = "(" seq ")" ;

list = "[" expr ("," expr)* "]" ;
```
