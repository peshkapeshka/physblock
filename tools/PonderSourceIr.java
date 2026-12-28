// Read-only AST capture of official Create Ponder Java. No Java source from
// the archive is compiled, loaded, attributed or executed. JDK parses only.
// SPDX-License-Identifier: MIT
import com.sun.source.tree.*;
import com.sun.source.util.*;
import java.io.*;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.zip.*;
import javax.tools.*;

public final class PonderSourceIr {
    static Map<String,Object> obj(Object... pairs) {
        var out = new LinkedHashMap<String,Object>();
        for (int i=0; i<pairs.length; i+=2) out.put((String)pairs[i],pairs[i+1]);
        return out;
    }
    static void json(StringBuilder out, Object v) {
        if (v == null) { out.append("null"); return; }
        if (v instanceof Number || v instanceof Boolean) { out.append(v); return; }
        if (v instanceof CharSequence || v instanceof Character) {
            out.append('"');
            for (char c : v.toString().toCharArray()) {
                if (c=='"' || c=='\\') out.append('\\').append(c);
                else if (c<32) out.append(String.format("\\u%04x",(int)c));
                else out.append(c);
            }
            out.append('"'); return;
        }
        if (v instanceof Map<?,?> m) {
            out.append('{'); boolean first=true;
            for (var e:m.entrySet()) {
                if (!first) out.append(','); first=false;
                json(out,e.getKey()); out.append(':'); json(out,e.getValue());
            }
            out.append('}'); return;
        }
        if (v instanceof Iterable<?> xs) {
            out.append('['); boolean first=true;
            for (var x:xs) { if (!first) out.append(','); first=false; json(out,x); }
            out.append(']'); return;
        }
        throw new IllegalArgumentException(v.getClass().toString());
    }

    final CompilationUnitTree unit;
    final SourcePositions positions;
    PonderSourceIr(CompilationUnitTree unit, SourcePositions positions) {
        this.unit=unit; this.positions=positions;
    }
    long line(Tree t) { return unit.getLineMap().getLineNumber(positions.getStartPosition(unit,t)); }
    Object many(Iterable<? extends Tree> xs) {
        if (xs == null) return null;
        var out = new ArrayList<Object>();
        for (var x:xs) out.add(node(x));
        return out;
    }
    // Keep unsupported Java syntax as an explicit opaque node, never a no-op.
    Object node(Tree t) {
        if (t==null) return null;
        var o = obj("kind",t.getKind().name(),"line",line(t));
        if (t instanceof BlockTree a) o.put("body",many(a.getStatements()));
        else if (t instanceof ExpressionStatementTree a) o.put("expr",node(a.getExpression()));
        else if (t instanceof VariableTree a) { o.put("name",a.getName().toString()); o.put("type",a.getType()==null?null:a.getType().toString()); o.put("init",node(a.getInitializer())); }
        else if (t instanceof IdentifierTree a) o.put("name",a.getName().toString());
        else if (t instanceof MethodInvocationTree a) { o.put("callee",node(a.getMethodSelect())); o.put("args",many(a.getArguments())); }
        else if (t instanceof MemberSelectTree a) { o.put("recv",node(a.getExpression())); o.put("member",a.getIdentifier().toString()); }
        else if (t instanceof LiteralTree a) o.put("value",a.getValue());
        else if (t instanceof NewClassTree a) { o.put("type",a.getIdentifier().toString()); o.put("args",many(a.getArguments())); }
        else if (t instanceof NewArrayTree a) { o.put("dimensions",many(a.getDimensions())); o.put("init",many(a.getInitializers())); }
        else if (t instanceof ArrayAccessTree a) { o.put("expr",node(a.getExpression())); o.put("index",node(a.getIndex())); }
        else if (t instanceof ParenthesizedTree a) o.put("expr",node(a.getExpression()));
        else if (t instanceof TypeCastTree a) { o.put("type",a.getType().toString()); o.put("expr",node(a.getExpression())); }
        else if (t instanceof BinaryTree a) { o.put("left",node(a.getLeftOperand())); o.put("right",node(a.getRightOperand())); }
        else if (t instanceof UnaryTree a) o.put("expr",node(a.getExpression()));
        else if (t instanceof AssignmentTree a) { o.put("to",node(a.getVariable())); o.put("expr",node(a.getExpression())); }
        else if (t instanceof CompoundAssignmentTree a) { o.put("to",node(a.getVariable())); o.put("expr",node(a.getExpression())); }
        else if (t instanceof IfTree a) { o.put("cond",node(a.getCondition())); o.put("then",node(a.getThenStatement())); o.put("else",node(a.getElseStatement())); }
        else if (t instanceof ConditionalExpressionTree a) { o.put("cond",node(a.getCondition())); o.put("then",node(a.getTrueExpression())); o.put("else",node(a.getFalseExpression())); }
        else if (t instanceof ForLoopTree a) { o.put("init",many(a.getInitializer())); o.put("cond",node(a.getCondition())); o.put("update",many(a.getUpdate())); o.put("body",node(a.getStatement())); }
        else if (t instanceof EnhancedForLoopTree a) { o.put("var",node(a.getVariable())); o.put("items",node(a.getExpression())); o.put("body",node(a.getStatement())); }
        else if (t instanceof LambdaExpressionTree a) { o.put("params",many(a.getParameters())); o.put("body",node(a.getBody())); }
        else if (t instanceof ReturnTree a) o.put("expr",node(a.getExpression()));
        else o.put("opaque",t.toString());
        return o;
    }

    static final class Source extends SimpleJavaFileObject {
        final String source;
        Source(String entry, String source) {
            super(URI.create("mem:///" + entry), Kind.SOURCE);
            this.source=source;
        }
        @Override public CharSequence getCharContent(boolean ignoreEncodingErrors) { return source; }
    }

    public static void main(String[] args) throws Exception {
        if (args.length<2) throw new IllegalArgumentException("usage: java PonderSourceIr.java SOURCES.jar Class::method ...");
        var requested = new TreeMap<String,Set<String>>();
        for (var r: Arrays.copyOfRange(args,1,args.length)) {
            if (!r.matches("[A-Za-z][A-Za-z0-9]*::([A-Za-z][A-Za-z0-9]*|\\*)")) throw new IllegalArgumentException(r);
            var split=r.split("::");
            requested.computeIfAbsent(split[0],ignored->new TreeSet<>()).add(split[1]);
        }
        var compiler=ToolProvider.getSystemJavaCompiler();
        if (compiler==null) throw new IllegalStateException("a JDK is required");
        var sources=new ArrayList<Source>();
        try (var jar=new ZipFile(args[0])) {
            for (var cls:requested.keySet()) {
                var candidates=jar.stream().filter(e->e.getName().endsWith("/"+cls+".java")).toList();
                if (candidates.size()!=1) throw new IllegalArgumentException("ambiguous class "+cls);
                var ent=candidates.get(0);
                try (var input=jar.getInputStream(ent)) {
                    var bytes=input.readNBytes(1_048_577);
                    if (bytes.length>1_048_576) throw new IllegalArgumentException("oversized source");
                    sources.add(new Source(ent.getName(), new String(bytes,StandardCharsets.UTF_8)));
                }
            }
        }
        var diagnostics=new DiagnosticCollector<JavaFileObject>();
        var task=(JavacTask)compiler.getTask(null,null,diagnostics,List.of("-proc:none"),null,sources);
        // parse() only. Calling analyze() or generate() would violate this tool's intended boundary.
        var units=task.parse();
        var positions=Trees.instance(task).getSourcePositions();
        var results=new TreeMap<String,Object>();
        for (var unit:units) for (var tree:unit.getTypeDecls()) if (tree instanceof ClassTree top) {
            var wanted=requested.get(top.getSimpleName().toString());
            if (wanted==null) continue;
            var ir=new PonderSourceIr(unit,positions);
            var classes=new ArrayDeque<ClassTree>(List.of(top));
            while (!classes.isEmpty()) {
                var cls=classes.pop();
                var name=cls.getSimpleName().toString();
                for (var member:cls.getMembers()) {
                    // Nested classes only with Class::*; their methods are keyed by their own simple name.
                    if (member instanceof ClassTree inner && wanted.contains("*")) classes.add(inner);
                    if (!(member instanceof MethodTree m) || m.getBody()==null || !(wanted.contains("*") || wanted.contains(m.getName().toString()))) continue;
                    var key=name+"::"+m.getName()+(wanted.contains("*")?"/"+m.getParameters().size():"");
                    var value=obj("source",unit.getSourceFile().getName(),"line",ir.line(m),"parameters",ir.many(m.getParameters()),"body",ir.node(m.getBody()));
                    if (results.put(key,value)!=null) throw new IllegalArgumentException("overloaded storyboard: "+key);
                }
            }
        }
        for (var d:diagnostics.getDiagnostics()) if (d.getKind()==Diagnostic.Kind.ERROR)
            throw new IllegalArgumentException(d.toString());
        // Class::* captures every method of the class, so its size is not known beforehand.
        if (requested.values().stream().noneMatch(w->w.contains("*")) && results.size()!=requested.values().stream().mapToInt(Set::size).sum()) throw new IllegalArgumentException("missing storyboard");
        var out=new StringBuilder();
        json(out,results);
        System.out.println(out);
    }
}
