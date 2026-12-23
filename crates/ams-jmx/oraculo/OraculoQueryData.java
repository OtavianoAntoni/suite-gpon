import java.io.ByteArrayOutputStream;
import java.io.Externalizable;
import java.io.ObjectOutputStream;
import java.io.ObjectStreamClass;
import java.io.ObjectStreamField;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Type;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

import javax.management.ObjectName;

import org.jboss.marshalling.Marshaller;
import org.jboss.marshalling.MarshallerFactory;
import org.jboss.marshalling.Marshalling;
import org.jboss.marshalling.MarshallingConfiguration;

import com.alcatel.axs.management.MObjectType;

/**
 * Oraculo local do queryData(BidmQueryArgument). NAO abre conexao nenhuma.
 *
 * <pre>
 * javac -encoding UTF-8 -cp "PLATAFORMA\lib\*" -d SAIDA_CLASSES OraculoQueryData.java
 * java  -cp "PLATAFORMA\lib\*;SAIDA_CLASSES" OraculoQueryData PASTA_DE_SAIDA [campo=valor ...]
 * </pre>
 *
 * Imprime SUID, campos, construtores e constantes de BidmQueryArgument e do que ele referencia, e
 * grava queryData-molde.bin (o argumento) e queryData-invoke.bin (o fluxo de um invoke completo),
 * mais queryData-idm-invoke.bin e queryByMObjectId-invoke.bin (basicIdmQueryService).
 * Os objetos sao preenchidos por reflexao (QueryCondition nao tem construtor vazio): o atributo vai
 * em QueryOperand.m_attributeName, que e o m_firstOperand da condicao EQUALS. "campo=valor" troca
 * um campo do argumento (ex.: m_useSmaQueryPlugin=true); com "condicao." ou "operando." na frente,
 * troca da condicao ou do operando (ex.: condicao.m_expectedType=java.lang.String).
 */
public class OraculoQueryData {
    /** Iguais as constantes de consulta.rs. */
    private static final String MARCA_ATRIBUTO = "AMSJMXMOLDEATRIBUTO";
    private static final String MARCA_VALOR = "AMSJMXMOLDEVALOR";
    private static final String CLASSE = "com.alcatel.axs.api.bidm.BidmQueryArgument";
    private static final String OBJETO = "application.sma:service=smaCustomGroupQueryPlugin";
    private static final String OBJETO_IDM =
            "application.bidm:service=basicIdmQueryService,type=vaddapp";
    private static final String PACOTE_CONSULTA = "com.alcatel.axs.management.query.";
    private static final Set<Class<?>> DESCRITAS = new HashSet<Class<?>>();

    public static void main(String[] args) throws Exception {
        if (args.length < 1) {
            System.out.println("uso: OraculoQueryData <pasta-de-saida> [campo=valor ...]");
            System.exit(2);
        }
        Class<?> classeArgumento = Class.forName(CLASSE);
        descrever(classeArgumento);
        for (String nome : new String[] {"com.alcatel.axs.api.bidm.BidmQueryResult",
                "com.alcatel.axs.api.bidm.BidmDataVO"}) {
            try {
                descrever(Class.forName(nome));
            } catch (ClassNotFoundException e) {
                System.out.println(nome + " nao encontrada");
            }
        }

        Class<?> classeCondicao = Class.forName(PACOTE_CONSULTA + "QueryCondition");
        Class<?> classeOperando = Class.forName(PACOTE_CONSULTA + "QueryOperand");
        Class<?> classeOperador = Class.forName(PACOTE_CONSULTA + "QueryConditionOperator");
        descrever(classeCondicao);
        descrever(classeOperando);
        descrever(classeOperador);
        descrever(Class.forName(PACOTE_CONSULTA + "Query"));

        /* O atributo vai no operando; a mesma String vai em m_attributeNames. */
        Object operando = novo(classeOperando);
        definir(operando, campo(classeOperando, "m_attributeName"), MARCA_ATRIBUTO);

        /* m_secondOperand, m_query e m_expectedType ficam nulos: o uso no cliente nao foi medido. */
        Object condicao = novo(classeCondicao);
        definir(condicao, campo(classeCondicao, "m_firstOperand"), operando);
        definir(condicao, campo(classeCondicao, "m_condition"),
                constante(classeOperador, "EQUALS", classeCondicao));
        definir(condicao, campo(classeCondicao, "m_value"), MARCA_VALOR);

        Object argumento = novo(classeArgumento);
        definir(argumento, campo(classeArgumento, "m_objectTypes"),
                lista(new MObjectType("nemodel.iSAM.6.2:service=ont,type=mobject")));
        definir(argumento, campo(classeArgumento, "m_queryConditions"), lista(condicao));
        Field logico = campo(classeArgumento, "m_logicOprerator");
        definir(argumento, logico, constante(logico.getType(), "AND", classeArgumento));
        definir(argumento, campo(classeArgumento, "m_attributeNames"), lista(MARCA_ATRIBUTO));
        definir(argumento, campo(classeArgumento, "m_neIds"), lista(Long.valueOf(1L)));
        definir(argumento, campo(classeArgumento, "m_maxRetrievalResults"), Integer.valueOf(20));

        for (int i = 1; i < args.length; i++) {
            String[] par = args[i].split("=", 2);
            Object alvo = argumento;
            String nome = par[0];
            if (nome.startsWith("condicao.")) {
                alvo = condicao;
                nome = nome.substring("condicao.".length());
            } else if (nome.startsWith("operando.")) {
                alvo = operando;
                nome = nome.substring("operando.".length());
            }
            Field f = campo(alvo.getClass(), nome);
            Class<?> t = f.getType();
            Object v;
            if (t == boolean.class) {
                v = Boolean.valueOf(par[1]);
            } else if (t == int.class) {
                v = Integer.valueOf(par[1]);
            } else if (t.isAssignableFrom(String.class)) {
                v = par[1];
            } else {
                v = constante(t, par[1], alvo.getClass());
            }
            definir(alvo, f, v);
        }
        System.out.println("-- argumento montado");
        for (Field f : campos(classeArgumento)) {
            f.setAccessible(true);
            System.out.println("    " + f.getName() + " = " + f.get(argumento));
        }

        MarshallerFactory fabrica = Marshalling.getProvidedMarshallerFactory("river");
        MarshallingConfiguration conf = new MarshallingConfiguration();
        conf.setVersion(2);

        ByteArrayOutputStream molde = new ByteArrayOutputStream();
        Marshaller m = fabrica.createMarshaller(conf);
        m.start(Marshalling.createByteOutput(molde));
        m.writeObject(argumento);
        m.finish();
        Files.write(Paths.get(args[0], "queryData-molde.bin"), molde.toByteArray());

        byte[] invoke = invoke(fabrica, conf, OBJETO, "queryData", new Object[] {argumento},
                new String[] {CLASSE});
        Files.write(Paths.get(args[0], "queryData-invoke.bin"), invoke);
        System.out.println("molde " + molde.size() + " bytes, invoke " + invoke.length + " bytes");
        Files.write(Paths.get(args[0], "queryData-idm-invoke.bin"), invoke(fabrica, conf,
                OBJETO_IDM, "queryData", new Object[] {argumento}, new String[] {CLASSE}));

        /* queryByMObjectId(tipo, id, false, false). O id e o mesmo do teste em consulta.rs. */
        Class<?> classeId = Class.forName("com.alcatel.axs.management.naming.MObjectId");
        Object id = classeId.getConstructor(String.class).newInstance(
                "/elementNr=1/rackNr=1/subrackNr=1/slotNr=1/portNr=1/ontNr=1");
        Object[] porId = {new MObjectType("nemodel.iSAM.6.2:service=ont,type=mobject"), id,
                Boolean.FALSE, Boolean.FALSE};
        String[] assinaturaPorId = {"com.alcatel.axs.management.MObjectType",
                "com.alcatel.axs.management.naming.MObjectId", "boolean", "boolean"};
        Files.write(Paths.get(args[0], "queryByMObjectId-invoke.bin"), invoke(fabrica, conf,
                OBJETO_IDM, "queryByMObjectId", porId, assinaturaPorId));
    }

    /** Mesma sequencia do ClientConnection.invoke do remoting-jmx v2. */
    private static byte[] invoke(MarshallerFactory fabrica, MarshallingConfiguration conf,
            String objeto, String operacao, Object[] argumentos, String[] assinatura)
            throws Exception {
        ByteArrayOutputStream saida = new ByteArrayOutputStream();
        Marshaller m = fabrica.createMarshaller(conf);
        m.start(Marshalling.createByteOutput(saida));
        m.writeObject(new ObjectName(objeto));
        m.writeByte(0x08);
        m.writeUTF(operacao);
        m.writeByte(0x05);
        m.writeInt(argumentos.length);
        for (Object argumento : argumentos) {
            m.writeObject(argumento);
        }
        m.writeByte(0x09);
        m.writeInt(assinatura.length);
        for (String tipo : assinatura) {
            m.writeUTF(tipo);
        }
        m.finish();
        return saida.toByteArray();
    }

    private static List<Object> lista(Object item) {
        List<Object> l = new ArrayList<Object>();
        l.add(item);
        return l;
    }

    private static List<Field> campos(Class<?> c) {
        List<Field> saida = new ArrayList<Field>();
        for (Class<?> atual = c; atual != null && atual != Object.class;
                atual = atual.getSuperclass()) {
            for (Field f : atual.getDeclaredFields()) {
                if (!Modifier.isStatic(f.getModifiers())) {
                    saida.add(f);
                }
            }
        }
        return saida;
    }

    private static Field campo(Class<?> c, String nome) {
        for (Field f : campos(c)) {
            if (f.getName().equals(nome)) {
                return f;
            }
        }
        throw new IllegalStateException(c.getName() + " sem o campo " + nome + ": " + campos(c));
    }

    private static void definir(Object alvo, Field f, Object valor) throws Exception {
        f.setAccessible(true);
        f.set(alvo, valor);
    }

    /** Constante de enum ou campo estatico de mesmo nome (no dono ou no proprio tipo). */
    private static Object constante(Class<?> tipo, String nome, Class<?> dono) throws Exception {
        if (tipo.isEnum()) {
            for (Object o : tipo.getEnumConstants()) {
                if (((Enum<?>) o).name().equals(nome)) {
                    return o;
                }
            }
        }
        for (Class<?> c : new Class<?>[] {dono, tipo}) {
            for (Field f : c.getDeclaredFields()) {
                if (Modifier.isStatic(f.getModifiers()) && f.getName().equals(nome)) {
                    f.setAccessible(true);
                    return f.get(null);
                }
            }
        }
        descrever(tipo);
        throw new IllegalStateException("sem a constante " + nome + " em " + tipo.getName()
                + " nem em " + dono.getName());
    }

    private static Object novo(Class<?> c) throws Exception {
        try {
            Constructor<?> k = c.getDeclaredConstructor();
            k.setAccessible(true);
            return k.newInstance();
        } catch (NoSuchMethodException e) {
            System.out.println("AVISO: " + c.getName()
                    + " sem construtor vazio; o que nao for atribuido fica nulo");
            Constructor<?> k = sun.reflect.ReflectionFactory.getReflectionFactory()
                    .newConstructorForSerialization(c, Object.class.getDeclaredConstructor());
            k.setAccessible(true);
            return k.newInstance();
        }
    }

    private static void visitar(Type t) {
        if (t instanceof ParameterizedType) {
            for (Type a : ((ParameterizedType) t).getActualTypeArguments()) {
                visitar(a);
            }
        } else if (t instanceof Class<?>) {
            Class<?> c = (Class<?>) t;
            if (c.getName().startsWith("com.alcatel")) {
                descrever(c);
            }
        }
    }

    private static boolean temWriteObject(Class<?> c) {
        try {
            c.getDeclaredMethod("writeObject", ObjectOutputStream.class);
            return true;
        } catch (NoSuchMethodException e) {
            return false;
        }
    }

    private static void descrever(Class<?> c) {
        if (!DESCRITAS.add(c)) {
            return;
        }
        ObjectStreamClass d = ObjectStreamClass.lookup(c);
        System.out.println("== " + c.getName()
                + (d == null ? " NAO serializavel" : " suid=" + d.getSerialVersionUID())
                + " enum=" + c.isEnum()
                + " externalizable=" + Externalizable.class.isAssignableFrom(c)
                + " writeObject=" + temWriteObject(c)
                + " super=" + (c.getSuperclass() == null ? "-" : c.getSuperclass().getName()));
        if (d != null) {
            for (ObjectStreamField f : d.getFields()) {
                System.out.println("    serial " + f.getType().getName() + " " + f.getName());
            }
        }
        if (c.isEnum()) {
            for (Object o : c.getEnumConstants()) {
                System.out.println("    constante " + ((Enum<?>) o).name());
            }
        }
        for (Constructor<?> k : c.getDeclaredConstructors()) {
            System.out.println("    construtor " + k);
        }
        for (Field f : c.getDeclaredFields()) {
            if (!Modifier.isStatic(f.getModifiers())) {
                visitar(f.getGenericType());
            } else if (!c.isEnum()) {
                System.out.println("    estatico " + f.getType().getName() + " " + f.getName());
            }
        }
        if (c.getSuperclass() != null) {
            visitar(c.getSuperclass());
        }
    }
}
