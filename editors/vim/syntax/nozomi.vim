" Vim syntax file for Nozomi. The words and patterns follow the VS Code grammar
" in `editors/vscode/syntaxes/nozomi.tmLanguage.json`.
if exists('b:current_syntax')
  finish
endif

syn keyword nozomiConditional if then else match with when
syn keyword nozomiLoop for while par break continue
syn keyword nozomiFlow return fail try await
syn keyword nozomiImport use mod
syn keyword nozomiKeyword let rec and in as fun function val deriving assert
syn keyword nozomiStorage struct enum trait impl type const
syn keyword nozomiModifier pub mut move ref async
syn keyword nozomiBoolean true false
syn keyword nozomiSelf self

" A word of the language is a name after a dot: `order.then other`.
syn match nozomiMember '\.\@<!\.[a-z_]\w*'

syn keyword nozomiPrimitive bool char f32 f64
syn match nozomiPrimitive '\<[iu]\(8\|16\|32\|64\|128\|size\)\>'
syn match nozomiConstant '\<[A-Z][A-Z0-9_]\+\>'
syn match nozomiType '\<[A-Z]\w*'

syn match nozomiNumber '\<0[xX]\w*'
syn match nozomiNumber '\<[0-9][0-9_]*\(\.[0-9][0-9_]*\([eE][+-]\?[0-9][0-9_]*\)\?\|[eE][+-]\?[0-9][0-9_]*\)\?'

syn match nozomiAttribute '^#\[.*\]$'
syn match nozomiLabel '\~\(\w\+\)\?'

syn match nozomiComment '//.*$' contains=nozomiTodo
syn region nozomiComment start='/\*' end='\*/' contains=nozomiComment,nozomiTodo
syn keyword nozomiTodo TODO FIXME XXX contained

syn match nozomiCharacter +'\(\\u{[0-9A-Fa-f]\+}\|\\.\|[^\\']\)'+
syn region nozomiString start=+"+ skip=+\\\\\|\\"+ end=+"+ contains=nozomiEscape,nozomiInterpolation
syn region nozomiRawString start=+\<r"+ end=+"+
syn match nozomiEscape '\\u{[0-9A-Fa-f]*}\|\\\_.' contained
syn region nozomiInterpolation matchgroup=nozomiInterpolationDelimiter start=+#{+ end=+}+ contained contains=TOP

hi def link nozomiConditional Conditional
hi def link nozomiLoop Repeat
hi def link nozomiFlow Statement
hi def link nozomiImport Include
hi def link nozomiKeyword Keyword
hi def link nozomiStorage StorageClass
hi def link nozomiModifier StorageClass
hi def link nozomiBoolean Boolean
hi def link nozomiSelf Keyword
hi def link nozomiPrimitive Type
hi def link nozomiType Type
hi def link nozomiConstant Constant
hi def link nozomiNumber Number
hi def link nozomiAttribute PreProc
hi def link nozomiLabel Label
hi def link nozomiComment Comment
hi def link nozomiTodo Todo
hi def link nozomiCharacter Character
hi def link nozomiString String
hi def link nozomiRawString String
hi def link nozomiEscape SpecialChar
hi def link nozomiInterpolationDelimiter Special

let b:current_syntax = 'nozomi'
